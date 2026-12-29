//! SRP submodule `part1_auditchainfilter` split from `evidence`.

#[allow(unused_imports)]
use super::*;

#[derive(Debug, Default, Clone)]
pub struct AuditChainFilter<'a> {
    pub correlation_id: Option<&'a str>,
    pub search: Option<&'a str>,
    pub category: Option<&'a str>,
    pub mode: Option<&'a str>,
    pub action_kind: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub window: Option<&'a str>,
    pub severity: Option<&'a str>,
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

pub(super) fn short_resource_name(raw: &str) -> String {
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

pub(super) fn human_actor_meta(actor: &str) -> (&'static str, &'static str, &'static str) {
    // An account name can hold the name of an agent, such as var.kim@example.com.
    if crate::people_names::is_account(actor) {
        return ("담당자", "담당자", "/agent-icons/var.svg");
    }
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
        (
            "Forseti",
            "정책 심의 엔진 (Forseti)",
            "/agent-icons/forseti.svg",
        )
    } else if has_tok("heimdall")
        || low.contains("measurement")
        || low.contains("observation")
        || low.contains("azure_log_observer")
    {
        (
            "Heimdall",
            "관측 수집기 (Heimdall)",
            "/agent-icons/heimdall.svg",
        )
    } else if has_tok("huginn")
        || low.contains("event_collector")
        || low.contains("inventory_observer")
        || low.contains("inventory_delta")
    {
        (
            "Huginn",
            "이벤트 수집기 (Huginn)",
            "/agent-icons/huginn.svg",
        )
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
        (
            "Muninn",
            "온톨로지 · 메모리 (Muninn)",
            "/agent-icons/muninn.svg",
        )
    } else if has_tok("norns") || low.contains("learner") {
        ("Norns", "학습 엔진 (Norns)", "/agent-icons/norns.svg")
    } else if has_tok("njord") || low.contains("finops") {
        ("Njord", "비용 거버넌스 (Njord)", "/agent-icons/njord.svg")
    } else if has_tok("freyr") || low.contains("capacity") || low.contains("forecast") {
        ("Freyr", "용량 · 예측 (Freyr)", "/agent-icons/freyr.svg")
    } else if has_tok("loki") || low.contains("chaos") {
        ("Loki", "카오스 검증 (Loki)", "/agent-icons/loki.svg")
    } else if low.contains("console-operator") || low.contains("console-v1-operator") {
        ("운영자", "운영자 (Console)", "/agent-icons/var.svg")
    } else {
        ("FDAI 시스템", "FDAI 운영 플랫폼", "/agent-icons/saga.svg")
    }
}

pub(super) fn target_icon_for(target: &str, resource_type: &str) -> &'static str {
    let combined = format!(
        "{} {}",
        target.to_ascii_lowercase(),
        resource_type.to_ascii_lowercase()
    );
    if combined.contains("postgres") || combined.contains("psql") || combined.contains("sql") {
        "/azure-icons/postgresql.svg"
    } else if combined.contains("container")
        || combined.contains("caj")
        || combined.contains("capp")
    {
        "/azure-icons/container-apps.svg"
    } else if combined.contains("aks") || combined.contains("kube") {
        "/azure-icons/kubernetes-services.svg"
    } else if combined.contains("keyvault")
        || combined.contains("key-vault")
        || combined.contains("kv-")
    {
        "/azure-icons/key-vault.svg"
    } else if combined.contains("redis") || combined.contains("cache") {
        "/azure-icons/cache-redis.svg"
    } else if combined.contains("loadbalancer")
        || combined.contains("load-balancer")
        || combined.contains("-lb")
    {
        "/azure-icons/load-balancer.svg"
    } else if combined.contains("gateway") {
        "/azure-icons/application-gateway.svg"
    } else if combined.contains("network.interface")
        || combined.contains("nsg")
        || combined.contains("security-group")
        || combined.contains("firewall")
    {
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

pub(super) fn humanize_target_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        return String::from("플랫폼 시스템");
    }
    let low = trimmed.to_ascii_lowercase();
    if low == "*.rego" || low.ends_with("/*.rego") {
        String::from("전체 정책 규칙 (OPA Rego)")
    } else if low == "compute.vm.environment-tag.required" {
        String::from("가상 머신 환경 태그 필수 정책")
    } else if low == "compute.vm-scale-set" || low.contains("vm-scale-set") || low.contains("vmss")
    {
        String::from("가상 머신 확장 집합 (VMSS)")
    } else if low == "compute.container-app-job" || low.contains("container-app-job") {
        String::from("컨테이너 앱 작업")
    } else if low == "compute.container-app" || low.contains("container-app") {
        String::from("컨테이너 앱")
    } else if low == "compute.aks" || low.contains("kubernetes") {
        String::from("AKS 클러스터")
    } else if low == "compute.vm" || low.contains("virtual-machine") {
        String::from("가상 머신")
    } else if low == "network.load-balancer"
        || low.contains("load-balancer")
        || low.contains("loadbalancer")
    {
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
    } else if low == "network.virtual-network"
        || low == "network.vnet"
        || low.contains("virtual-network")
    {
        String::from("가상 네트워크 (VNet)")
    } else if low == "network.private-endpoint" || low.contains("private-endpoint") {
        String::from("프라이빗 엔드포인트")
    } else if low == "network.security-group"
        || low == "network.nsg"
        || low.contains("security-group")
    {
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

pub(super) fn humanize_action_ko(raw: &str) -> &'static str {
    let ak = raw.trim().to_ascii_lowercase();
    match ak.as_str() {
        "hil.requested" => "담당자 승인 요청 생성",
        "hil.approved" => "담당자 승인 완료",
        "hil.own_restart_on" => "본인 요청 재시작 승인 허용",
        "hil.own_restart_off" => "본인 요청 재시작 승인 금지",
        "hil.rejected" => "담당자 승인 반려",
        "hil.timeout" | "hil.expired" | "hil.request.dispatch_unavailable" => {
            "승인 요청 기한 만료·차단"
        }
        "measurement.control_loop.v1" | "measurement.control_loop" => "운영 제어 루프 관측 완료",
        "observation-campaign.source-transition" => "관측 캠페인 상태 전이",
        "risk_gate.unified" => "통합 위험 게이트 평가",
        "rca.hypothesis" => "원인 분석 가설 도출",
        "chat_session_save" => "채팅 대화 저장",
        "control_loop.abstain" => "근거 부족으로 조치 보류",
        "control_loop.compliant" => "정책 준수 확인 완료",
        "control_loop.t0_evaluate" => "규칙 기반 정책 점검",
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
        "incident.open" => "장애 등록",
        "incident.opened" | "incident.detected" => "운영 이상(인시던트) 감지",
        "incident.resolved" => "운영 이상 해결 완료",
        "incident.transition" => "인시던트 상태 변경",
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
            } else if ak.starts_with("action.")
                || ak.starts_with("executor.")
                || ak.contains("remediate")
            {
                "안전 조치 실행"
            } else if ak.starts_with("policy.") || ak.starts_with("rule.") {
                "운영 정책 평가"
            } else if ak.starts_with("handover.") {
                "담당자 인수인계 관측"
            } else if ak.starts_with("runtime.")
                || ak.starts_with("process.")
                || ak.starts_with("step.")
            {
                "워크플로 실행 단계 기록"
            } else if ak.starts_with("mimir.") || ak.starts_with("rca.") {
                "원인 분석 기록"
            } else {
                "운영 감사 이벤트 기록"
            }
        }
    }
}

/// The action of an audit entry. A record that turned out to be a finding says so, because its
/// kind alone reads like any other change of state.
pub(super) fn audit_action_ko(action_kind: &str, reason: &str) -> &'static str {
    if action_kind.trim() == "incident.transition" && reason.trim() == "reclassified_as_finding" {
        "발견 사항으로 재분류"
    } else {
        humanize_action_ko(action_kind)
    }
}

pub(super) fn fmt_ko_num(n: i64) -> String {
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

/// Names the resource a rule applies to from the first part of its id, so a rule about resource
/// groups is never described as a storage rule. Returns `None` for types without a known name.
fn rule_target_ko(low: &str) -> Option<&'static str> {
    match low.split('.').next().unwrap_or("") {
        "object-storage" | "storage-account" => Some("스토리지"),
        "resource-group" => Some("리소스 그룹"),
        "compute" => Some("가상 머신"),
        "postgresql-server" => Some("PostgreSQL 서버"),
        "secret-store" => Some("Key Vault"),
        "kubernetes" => Some("AKS 클러스터"),
        "container-registry" => Some("컨테이너 레지스트리"),
        _ => None,
    }
}

fn rule_label_for_target_ko(low: &str, requirement: &str) -> String {
    rule_target_ko(low).map_or_else(
        || requirement.to_string(),
        |target| format!("{target} {requirement}"),
    )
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
    } else if low.contains("outbound-connector")
        || low.contains("private-cluster-observer")
        || low.contains("private_cluster_observer")
    {
        String::from("AKS 아웃바운드 커넥터 비공개 클러스터 관측기")
    } else if low == "kubernetes.cluster.private-cluster" || low.contains("private-cluster") {
        String::from("AKS 비공개 클러스터 구성 기준")
    } else if low.contains("private-endpoint") {
        rule_label_for_target_ko(&low, "프라이빗 엔드포인트 필수 기준")
    } else if low == "postgresql-server.high-availability"
        || (low.contains("postgresql") && low.contains("high-availability"))
    {
        String::from("PostgreSQL 고가용성 구성 기준")
    } else if low == "secret-store.purge-protection.enabled" || low.contains("purge-protection") {
        String::from("Key Vault 영구 삭제 보호 필수 기준")
    } else if low.contains("cost-center-tag") {
        rule_label_for_target_ko(&low, "cost-center 태그 필수 기준")
    } else if low.contains("owner-tag") {
        rule_label_for_target_ko(&low, "owner 태그 필수 기준")
    } else if low.contains("managed-identity") {
        String::from("가상 머신 관리 ID 할당 기준")
    } else if low.contains("environment-tag") {
        rule_label_for_target_ko(&low, "필수 environment 태그 기준")
    } else if low.contains("snapshot") {
        String::from("디스크 스냅샷 정책 기준")
    } else if low.contains("zone-redundancy") {
        String::from("가용성 영역 이중화 기준")
    } else if low.contains("object-storage") && low.contains("encryption-at-rest") {
        String::from("스토리지 이중 암호화 기준")
    } else if low.contains("encryption-at-rest") {
        rule_label_for_target_ko(&low, "저장 데이터 암호화 기준")
    } else if low.contains("object-storage") && low.contains("https-only") {
        String::from("스토리지 HTTPS 전용 전송 기준")
    } else if low.contains("object-storage") && low.contains("min-tls") {
        String::from("스토리지 최소 TLS 버전 기준")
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
        "remediate.set-tls-policy" => String::from("암호화 전송 설정"),
        "remediate.enable-encryption" => String::from("암호화 켜기"),
        "remediate.enable-zone-redundancy" => String::from("가용성 영역 이중화 켜기"),
        "remediate.enable-diagnostic-settings" => String::from("진단 로그 켜기"),
        "remediate.enable-backup-protection" => String::from("백업 보호 켜기"),
        "remediate.enable-purge-protection" => String::from("영구 삭제 보호 켜기"),
        "remediate.disable-public-access" => String::from("공용 접근 차단"),
        "remediate.restrict-network-access" => String::from("네트워크 접근 제한"),
        "remediate.right-size-role" => String::from("과한 권한 줄이기"),
        "remediate.enable-rbac" => String::from("역할 기반 접근 제어 켜기"),
        "remediate.set-retention-policy" => String::from("보관 기간 설정"),
        "remediate.rotate-secret" => String::from("비밀 값 교체"),
        "remediate.remove-orphan-resource" => String::from("쓰지 않는 리소스 정리"),
        "remediate.right-size" => String::from("크기 조정"),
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

pub(super) fn humanize_reason_ko(raw: &str) -> String {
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
    } else if low == "reclassified_as_finding" {
        String::from("서비스 영향이 아니라 규칙 위반이어서 발견 사항으로 바꿨습니다.")
    } else if low == "hil" {
        String::from("담당자 승인 필요")
    } else if low == "deny" || low == "block" {
        String::from("정책 차단")
    } else if low == "allow" {
        String::from("허용")
    } else if low == "abstain" {
        String::from("판단 보류")
    } else if let Some(tag_key) = low.strip_prefix("missing_required_tag:") {
        let tag_label = match tag_key.trim() {
            "cost_center" => "비용 센터(cost_center)",
            "owner" => "담당자(owner)",
            "environment" | "env" => "운영 환경(environment)",
            other => other,
        };
        format!("필수 태그 누락: {tag_label}")
    } else if low.starts_with("t0_opa_eval:") || low.starts_with("t0_eval:") {
        let body = trimmed.split_once(':').map_or("", |(_, b)| b);
        let mut parts: Vec<String> = Vec::new();
        for tok in body.split(',') {
            let t = tok.trim();
            if let Some((k, v)) = t.split_once('=') {
                let v = v.trim();
                match k.trim().to_ascii_lowercase().as_str() {
                    "resources" => parts.push(format!("대상 {v}개")),
                    "open" => parts.push(format!("미해결 위반 {v}건")),
                    "compliant" => parts.push(format!("준수 {v}건")),
                    "abstained" => parts.push(format!("판단 보류 {v}건")),
                    "denied" | "blocked" => parts.push(format!("차단 {v}건")),
                    _ => {}
                }
            }
        }
        if parts.is_empty() {
            String::from("규칙 기반 정책 점검 완료")
        } else {
            format!("규칙 점검 결과 ({})", parts.join(" · "))
        }
    } else if let Some(rest) = trimmed.strip_prefix("policy_violation:") {
        format!("정책 기준 위반: {}", rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix("drift_detected:") {
        format!("구성 변경 이탈 감지: {}", rest.trim())
    } else {
        trimmed.chars().take(180).collect()
    }
}

pub(super) fn target_display_or_empty(target: &str) -> String {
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
) -> (
    &'static str,
    &'static str,
    &'static str,
    String,
    String,
    &'static str,
) {
    let ak = action_kind.trim().to_ascii_lowercase();
    let target_ko = target_display_or_empty(target);
    let rule_ko = humanize_rule_id_ko(rule_id);
    let rem_ko = humanize_remediation_action_ko(action_type);
    let action_ko = audit_action_ko(action_kind, reason);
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
            format!(
                "{target_phrase} {act_part}통합 위험 게이트가 검토해 '{dec_ko}'로 판정했습니다."
            ),
            "intent",
        );
    }
    if ak.contains("rollback")
        || ak.contains("remediate")
        || ak.starts_with("action.")
        || ak.starts_with("executor.")
    {
        let act_label = if !rem_ko.is_empty() {
            rem_ko.as_str()
        } else {
            action_ko
        };
        if mode.eq_ignore_ascii_case("shadow") {
            return (
                "action",
                "neutral",
                "감시 전용 기록",
                format!("{subj}: {act_label} (실행 안 함)"),
                format!("{target_phrase} '{act_label}' 조치를 감시 전용으로 기록했습니다. 실제로 실행하지 않았습니다."),
                "close",
            );
        }
        return (
            "action",
            "sre",
            if ak.contains("rollback") {
                "안전 롤백"
            } else {
                "조치 기록"
            },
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
        let why = if !reason_ko.is_empty() {
            reason_ko
        } else {
            String::from("일치 규칙 없음")
        };
        return (
            "observe",
            "neutral",
            "판단 보류 (정보 부족)",
            format!("{subj}: {why}으로 조치 보류"),
            format!(
                "{target_phrase} 규칙 기반 확인 정보가 충분하지 않아 자동 조치 없이 보류했습니다."
            ),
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
        let why = if !reason_ko.is_empty() {
            reason_ko
        } else {
            String::from("T0 결정론 규칙 평가")
        };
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
        let why = if !reason_ko.is_empty() {
            reason_ko
        } else {
            String::from("유사 사례 평가")
        };
        return (
            "observe",
            "neutral",
            "유사 사례 평가",
            format!("{subj}: 과거 사례 대조 결과 {why}"),
            format!("{target_phrase} 과거 검증 사례와의 유사도를 비교 평가했으며 기준 미달 시 보류합니다."),
            "observe",
        );
    }
    if ak.starts_with("measurement.")
        || ak.starts_with("observation")
        || ak.starts_with("runtime.")
        || ak.starts_with("mimir.")
        || ak.starts_with("handover.")
    {
        let is_rego_bundle = {
            let tl = target.trim().to_ascii_lowercase();
            tl == "*.rego" || tl.ends_with("/*.rego") || tl.ends_with(".rego")
        };
        let meas_subj = if ak.starts_with("measurement.control_loop")
            && is_rego_bundle
            && !target_ko.is_empty()
        {
            target_ko.as_str()
        } else {
            subj.as_str()
        };
        return (
            "observe",
            "live",
            "관측·상태 기록",
            format!("{meas_subj}: {action_ko}"),
            format!("{target_phrase} 최신 운영 상태 스냅샷을 수집해 변경 불가 운영 이력에 기록했습니다."),
            "close",
        );
    }
    (
        super::audit_scope::category_of(&ak),
        "live",
        "원장 기록 완료",
        format!("{subj}: {action_ko}"),
        format!("{target_phrase} '{action_ko}' 이벤트가 무결성 체인에 봉인되었습니다."),
        "close",
    )
}

pub(super) use fdai_domain_core::audit_hash_chain::verify_hash_ancestry_window;

pub(super) async fn check_head_integrity(db: &DbHandle, window: usize) -> Option<(usize, usize, Option<i64>)> {
    let lim = window.clamp(2, 100);
    let fetch_lim = (lim.saturating_mul(4)).clamp(8, 400);
    let sql = format!(
        "SELECT seq, previous_hash, entry_hash FROM audit_log ORDER BY seq DESC LIMIT {fetch_lim}"
    );
    let res = db.query_single_readonly(&sql).await.ok()?;
    let parsed: Vec<(i64, String, String)> = res
        .rows
        .iter()
        .filter_map(|r| {
            let seq = cell_i64(r, 0)?;
            Some((seq, cell_str(r, 1), cell_str(r, 2)))
        })
        .collect();
    // Without a readable record nothing was checked, and that is not "no gap".
    Some(verify_hash_ancestry_window(&parsed, lim)).filter(|(_, checked, _)| *checked > 0)
}

pub(super) fn json_non_empty_str(
    map: &serde_json::Map<String, Value>,
    key: &str,
) -> Option<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

pub(super) fn json_set_if_empty(map: &mut serde_json::Map<String, Value>, key: &str, value: &str) {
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

pub(super) fn entry_nested_str(map: &serde_json::Map<String, Value>, keys: &[&str]) -> String {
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
    let ts = [
        "recorded_at",
        "timestamp",
        "occurred_at",
        "created_at",
        "event_time",
    ]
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
        .or_else(|| json_non_empty_str(obj, "target").filter(|s| !s.eq_ignore_ascii_case("system")))
        .unwrap_or_else(|| {
            entry_nested_str(
                obj,
                &[
                    "resource_id",
                    "target_resource_ref",
                    "resource_ref",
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
    let rule_id =
        json_non_empty_str(obj, "rule_id").unwrap_or_else(|| entry_nested_str(obj, &["rule_id"]));
    let reason = json_non_empty_str(obj, "reason")
        .unwrap_or_else(|| entry_nested_str(obj, &["rca_cause", "reason", "t1_reason"]));
    let decision = json_non_empty_str(obj, "decision")
        .or_else(|| json_non_empty_str(obj, "outcome"))
        .unwrap_or_else(|| entry_nested_str(obj, &["decision", "outcome"]));
    let action_type = json_non_empty_str(obj, "action_type")
        .unwrap_or_else(|| entry_nested_str(obj, &["action_type"]));
    let severity =
        json_non_empty_str(obj, "severity").unwrap_or_else(|| entry_nested_str(obj, &["severity"]));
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
    json_set_if_empty(
        obj,
        "target_icon",
        target_icon_for(&target_ref, &resource_type),
    );

    if !action_kind.is_empty() {
        json_set_if_empty(obj, "action_label_ko", audit_action_ko(&action_kind, &reason));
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
    audit_scope::adopt_upstream_audit_paging(payload);
    if db.is_configured() {
        audit_scope::add_ledger_overview(db, payload).await;
    }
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
        severity_bucket: String,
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
             COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', NULLIF(entry->>'resource_ref', ''), entry->>'subject_ref', entry->>'resource_type', ''), \
             COALESCE(entry->>'resource_type', ''), \
             COALESCE(entry->>'rule_id', ''), \
             COALESCE(entry->>'rca_cause', entry->>'reason', entry->>'t1_reason', ''), \
             COALESCE(entry->>'decision', entry->>'outcome', ''), \
             COALESCE(entry->>'action_type', ''), \
             COALESCE(entry->>'idempotency_key', ''), \
             COALESCE(entry->>'severity', ''), \
             COALESCE(entry->>'approval_id', entry->>'request_id', ''), \
             {severity_bucket} \
             FROM audit_log WHERE seq IN ({seq_in})",
            severity_bucket = audit_scope::severity_bucket_sql()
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
            FROM operator_incident_projection WHERE valid_to_seq IS NULL ORDER BY last_seq DESC LIMIT 40";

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
                        severity_bucket: cell_str(r, 18),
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
                json_set_if_empty(obj, "severity_bucket", &row.severity_bucket);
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

/// The parts of a stored record that say what happened, in the shape the operator service returns
/// (`entry`). Filtered lists and older pages read the ledger directly and need them too.
const ENTRY_DETAIL_KEYS: &[&str] = &[
    "agent",
    "approver",
    "cause_topic",
    "changes_in_hour",
    "contract",
    "decision",
    "drill",
    "gate_route",
    "hypothesis",
    "initiator",
    "kind",
    "measured_severity",
    "outcome",
    "own_request",
    "predicted_outcome",
    "previous_state",
    "reason",
    "requested_by",
    "resource_name",
    "resource_ref",
    "resource_type",
    "rollback",
    "route",
    "rule_title",
    "score",
    "severity",
    "state",
    "symptom",
    "title",
];

pub(super) fn entry_detail_sql() -> String {
    let pairs: Vec<String> = ENTRY_DETAIL_KEYS
        .iter()
        .map(|k| format!("'{k}', entry->>'{k}'"))
        .collect();
    format!("json_strip_nulls(json_build_object({}))::text", pairs.join(", "))
}

pub async fn fetch_audit_chain_filtered(db: &DbHandle, f: &AuditChainFilter<'_>) -> Value {
    let lim = clamp_limit(f.limit, 25, 100);
    let mut clauses: Vec<String> = Vec::new();
    let mut has_non_seq_filter = false;
    // Later pages keep the totals of the first page, so they skip the ledger-wide queries.
    let skip_kpi = f.before_seq.is_some();
    let actor_counts = if !skip_kpi || f.agent.is_some() {
        audit_scope::fetch_actor_counts(db).await
    } else {
        None
    };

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
            format!("COALESCE(entry->>'resource_id', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'target_resource_ref', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'subject_ref', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'target', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'resource_ref', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'title', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'reason', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'idempotency_key', '') ILIKE {pat} ESCAPE '\\'"),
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
        if let Some(cond) = audit_scope::category_sql(cat) {
            clauses.push(cond);
            has_non_seq_filter = true;
        }
    }
    if let Some(cond) = f.severity.and_then(audit_scope::severity_filter_sql) {
        clauses.push(cond);
        has_non_seq_filter = true;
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
            clauses.push(String::from(
                "mode IN ('auto', 'autonomous', 'auto_remediate')",
            ));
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
        if let Some(cond) = actor_counts
            .as_deref()
            .and_then(|a| audit_scope::actor_filter_sql(a, ag))
        {
            clauses.push(cond);
        } else {
            let pat = quote_like_contains(ag);
            let mut agent_ors = vec![format!("actor ILIKE {pat} ESCAPE '\\'")];
            let low = ag.to_ascii_lowercase();
            let aliases: &[(&[&str], &str)] = &[
                (
                    &["odin", "제어 루프", "오케스트"],
                    "actor ILIKE '%odin%' OR actor ILIKE '%control_loop%'",
                ),
                (
                    &["heimdall", "관측", "측정"],
                    "actor ILIKE '%heimdall%' OR actor ILIKE '%measurement%' OR actor ILIKE '%observ%'",
                ),
                (
                    &["huginn", "이벤트 수집"],
                    "actor ILIKE '%huginn%' OR actor ILIKE '%event_collector%'",
                ),
                (
                    &["mimir", "원인 분석", "rca"],
                    "actor ILIKE '%mimir%' OR actor ILIKE '%rca%'",
                ),
                (
                    &["saga", "운영 이력", "운영 이력"],
                    "actor ILIKE '%saga%' OR actor ILIKE '%audit%'",
                ),
                (
                    &["var", "위험 평가", "승인 절차", "hil"],
                    "actor ILIKE '%var%' OR actor ILIKE '%hil%' OR actor ILIKE '%risk%'",
                ),
                (
                    &["thor", "안전 실행", "실행"],
                    "actor ILIKE '%thor%' OR actor ILIKE '%executor%'",
                ),
                (
                    &["vidar", "효과 검증"],
                    "actor ILIKE '%vidar%' OR actor ILIKE '%verif%'",
                ),
                (
                    &["forseti", "정책", "규칙"],
                    "actor ILIKE '%forseti%' OR actor ILIKE '%policy%'",
                ),
                (
                    &["bragi", "대화", "내레이터", "알림"],
                    "actor ILIKE '%bragi%' OR actor ILIKE '%conversation%' OR actor ILIKE '%handover%'",
                ),
                (
                    &["muninn", "온톨로지", "메모리"],
                    "actor ILIKE '%muninn%' OR actor ILIKE '%ontology%'",
                ),
                (
                    &["norns", "학습"],
                    "actor ILIKE '%norns%' OR actor ILIKE '%learner%'",
                ),
                (
                    &["njord", "비용"],
                    "actor ILIKE '%njord%' OR actor ILIKE '%finops%' OR actor ILIKE '%cost%'",
                ),
                (
                    &["freyr", "용량", "예측"],
                    "actor ILIKE '%freyr%' OR actor ILIKE '%capacity%' OR actor ILIKE '%forecast%'",
                ),
                (
                    &["loki", "카오스"],
                    "actor ILIKE '%loki%' OR actor ILIKE '%chaos%'",
                ),
                (
                    &["human", "운영자", "승인자"],
                    "actor ILIKE '%human%' OR actor ILIKE '%operator%'",
                ),
            ];
            for (keys, cond) in aliases {
                if keys.iter().any(|k| low.contains(*k) || ag.contains(*k)) {
                    agent_ors.push((*cond).to_string());
                }
            }
            clauses.push(format!("({})", agent_ors.join(" OR ")));
        }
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
    if let Some(from_s) = f.from_seq.filter(|&v| v > 0) {
        clauses.push(format!("seq >= {from_s}"));
    }
    if let Some(through_s) = f.through_seq.filter(|&v| v > 0) {
        clauses.push(format!("seq <= {through_s}"));
    }
    let filter_where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    if let Some(seq) = f.before_seq.filter(|&v| v > 0) {
        clauses.push(format!("seq < {seq}"));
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
         COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', NULLIF(entry->>'resource_ref', ''), entry->>'subject_ref', entry->>'resource_type', ''), \
         COALESCE(entry->>'resource_type', ''), \
         COALESCE(entry->>'rule_id', ''), \
         COALESCE(entry->>'rca_cause', entry->>'reason', entry->>'t1_reason', ''), \
         COALESCE(entry->>'decision', entry->>'outcome', ''), \
         COALESCE(entry->>'action_type', ''), \
         COALESCE(entry->>'idempotency_key', ''), \
         COALESCE(entry->>'tier', entry->>'rca_tier', ''), \
         COALESCE(entry->>'severity', ''), \
         COALESCE(entry->>'approval_id', entry->>'request_id', ''), \
         {severity_bucket}, \
         {detail} \
         FROM audit_log {where_sql} ORDER BY seq DESC LIMIT {fetch_lim}",
        severity_bucket = audit_scope::severity_bucket_sql(),
        detail = entry_detail_sql()
    );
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
        FROM operator_incident_projection WHERE valid_to_seq IS NULL ORDER BY last_seq DESC LIMIT 40";

    let match_count_sql = if !skip_kpi && !filter_where_sql.is_empty() {
        Some(format!("SELECT count(*) FROM audit_log {filter_where_sql}"))
    } else {
        None
    };
    let (rows_res, kpi_opt, match_count_opt, hil_res, inc_res) = tokio::join!(
        db.query_single_readonly(&sql),
        async {
            if skip_kpi {
                None
            } else {
                audit_scope::fetch_ledger_totals(db).await
            }
        },
        async {
            if let Some(ref msql) = match_count_sql {
                Some(db.query_single_readonly(msql).await)
            } else {
                None
            }
        },
        db.query_single_readonly(hil_park_sql),
        db.query_single_readonly(incident_sql),
    );
    let Ok(res) = rows_res else {
        return db.not_measured("evidence", "/api/v1/evidence/audit", "postgres_unreachable");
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
                hil_by_approval
                    .entry(meta.approval_id.clone())
                    .or_insert(meta);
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

    let mut window_links: Vec<(i64, String, String)> = Vec::with_capacity(slice_len);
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

        if let Some(cur_seq) = seq {
            window_links.push((cur_seq, prev_hash.clone(), entry_hash.clone()));
        }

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
        let action_label_ko = audit_action_ko(&action_kind, &reason);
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
            let sev_part = if severity_label_ko.is_empty() {
                "운영"
            } else {
                severity_label_ko
            };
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
            "severity_bucket": cell_str(r, 19),
            "entry": serde_json::from_str::<Value>(&cell_str(r, 20)).unwrap_or(Value::Null),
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

    let (link_gaps, window_verified) = if !has_non_seq_filter {
        let (g, w, _) = verify_hash_ancestry_window(&window_links, slice_len.max(1));
        (g, w)
    } else {
        (0_usize, items.len())
    };
    let (final_gaps, checked_window) = if has_non_seq_filter {
        match check_head_integrity(db, 25).await {
            Some((g, w, _)) => (g, w),
            None => (link_gaps, window_verified),
        }
    } else {
        (link_gaps, window_verified)
    };

    // A count that was not read stays null; the number of rows on this page is not a total.
    let total_count = kpi_opt.map(|t| t.total);
    let matching_record_count = match match_count_opt {
        Some(res) => res
            .ok()
            .and_then(|mr| mr.rows.first().and_then(|row| cell_i64(row, 0))),
        None => total_count,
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
    let integrity = audit_scope::integrity_json(final_gaps, checked_window, total_count);

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "progressive_disclosure": true,
        "audit_integrity": integrity.clone(),
        "summary": {
            "matching_record_count": matching_record_count,
            "kpis": kpi_opt.map(audit_scope::LedgerTotals::kpis),
            "actors": actor_counts.as_deref().map(audit_scope::actor_options),
            "integrity": integrity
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

#[cfg(test)]
mod audit_action_tests {
    use super::*;

    #[test]
    fn a_reclassified_record_says_so() {
        assert_eq!(
            audit_action_ko("incident.transition", "reclassified_as_finding"),
            "발견 사항으로 재분류"
        );
        assert_eq!(audit_action_ko("incident.transition", "resolved"), "인시던트 상태 변경");
        assert!(!humanize_reason_ko("reclassified_as_finding").contains('_'));
    }
}
