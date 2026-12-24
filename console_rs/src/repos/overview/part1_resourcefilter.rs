//! SRP submodule `part1_resourcefilter` split from `overview`.

#[allow(unused_imports)]
use super::*;

#[derive(Debug, Clone, Default)]
pub struct ResourceFilter<'a> {
    pub subscription: &'a str,
    pub resource_group: Option<&'a str>,
    pub resource_type: &'a str,
    pub status: &'a str,
    pub env: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub search: Option<&'a str>,
    pub lens: &'a str,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

pub(super) fn cell_f64(row: &[Option<String>], idx: usize) -> Option<f64> {
    row.get(idx)
        .and_then(|v| v.as_deref())
        .and_then(|s| s.trim().parse::<f64>().ok())
}

pub(super) fn cell_bool(row: &[Option<String>], idx: usize) -> Option<bool> {
    row.get(idx)
        .and_then(|v| v.as_deref())
        .map(|s| matches!(s.trim(), "t" | "true" | "TRUE" | "1"))
}

pub(super) fn ratio_opt(num: i64, den: i64) -> Option<f64> {
    if den <= 0 {
        None
    } else {
        Some((num as f64) / (den as f64))
    }
}

pub(super) fn pct_rounded(num: i64, den: i64) -> Option<f64> {
    ratio_opt(num, den).map(|r| (r * 1000.0).round() / 10.0)
}

pub(super) fn period_interval_sql(period: &str) -> &'static str {
    match period {
        "1d" => "1 day",
        "7d" => "7 days",
        "90d" => "90 days",
        _ => "30 days",
    }
}

pub(super) fn llm_range_interval_sql(range: &str) -> &'static str {
    match range {
        "24h" => "24 hours",
        "7d" => "7 days",
        _ => "30 days",
    }
}

pub(super) fn dashboard_window_interval_sql(window: &str) -> &'static str {
    match window {
        "1m" => "1 minute",
        "1h" => "1 hour",
        "24h" => "24 hours",
        "7d" => "7 days",
        "30d" => "30 days",
        _ => "15 minutes",
    }
}

pub(super) fn dashboard_window_seconds(window: &str) -> f64 {
    match window {
        "1m" => 60.0,
        "1h" => 3600.0,
        "24h" => 86400.0,
        "7d" => 604800.0,
        "30d" => 2592000.0,
        _ => 900.0,
    }
}

pub(super) fn dashboard_window_default_axis(window: &str) -> [&'static str; 4] {
    match window {
        "1m" => ["-60s", "-40s", "-20s", "현재"],
        "1h" => ["-60m", "-40m", "-20m", "현재"],
        "24h" => ["-24h", "-16h", "-8h", "현재"],
        "7d" => ["-7d", "-5d", "-2d", "현재"],
        "30d" => ["-30d", "-20d", "-10d", "현재"],
        _ => ["-15m", "-10m", "-5m", "현재"],
    }
}

pub fn classify_audit_series(action_kind: &str) -> &'static str {
    let k = action_kind.trim().to_ascii_lowercase();
    if k.starts_with("hil.") {
        "human"
    } else if k.contains("escape")
        || k.contains("policy_violation")
        || k.contains("security")
        || k == "risk_gate.unified"
        || k == "mimir.rule-source.observed"
    {
        "sec"
    } else if k == "rca.hypothesis"
        || k == "control_loop.abstain"
        || k == "control_loop.t0_evaluate"
        || k == "control_loop.t1_evaluate"
        || k == "control_loop.t2_evaluate"
        || k == "analyzer.finding.detected"
        || k.starts_with("observation-campaign.")
        || k.starts_with("observation_campaign.")
    {
        "sre"
    } else {
        "auto"
    }
}

/// Maps explicit severity (from `hil_park`, `audit_log.entry`, or `operator_incident_projection`)
/// or an honest action-kind baseline onto `(canonical_severity, y_band 0..=4)`.
/// Never fabricates synthetic high numeric risk scores (e.g. 86..87) for low-severity events.
pub fn normalize_event_severity(raw: &str, action_kind: &str) -> (&'static str, i64) {
    let s = raw.trim().to_ascii_lowercase();
    match s.as_str() {
        "critical" | "sev1" | "p0" => return ("critical", 4),
        "high" | "sev2" | "p1" => return ("high", 3),
        "medium" | "moderate" | "sev3" | "p2" => return ("medium", 2),
        "low" | "sev4" | "p3" => return ("low", 1),
        "info" | "informational" | "none" => return ("info", 0),
        _ => {}
    }
    let k = action_kind.trim().to_ascii_lowercase();
    if k.contains("escape") || k.contains("policy_violation") {
        ("critical", 4)
    } else if k.contains("security") {
        ("high", 3)
    } else if k == "hil.timeout"
        || k == "risk_gate.unified"
        || k == "rca.hypothesis"
        || k == "analyzer.finding.detected"
    {
        ("medium", 2)
    } else if k.starts_with("hil.")
        || k == "control_loop.abstain"
        || k == "control_loop.t0_evaluate"
        || k == "control_loop.t1_evaluate"
        || k == "control_loop.t2_evaluate"
        || k.starts_with("observation-campaign.")
        || k.starts_with("observation_campaign.")
    {
        ("low", 1)
    } else {
        ("info", 0)
    }
}

/// Extracts the target resource reference from canonical FDAI idempotency keys of the form
/// `inventory-delta:<hash>::<rule_id>::<resource_ref>[:hil_request]`.
pub fn extract_resource_from_idempotency_key(idem: &str) -> String {
    let mut parts = idem.split("::");
    let _prefix = parts.next();
    let _rule = parts.next();
    let Some(raw_ref) = parts.next() else {
        return String::new();
    };
    let trimmed = raw_ref
        .strip_suffix(":hil_request")
        .or_else(|| raw_ref.strip_suffix(":hil_timeout"))
        .or_else(|| raw_ref.strip_suffix(":execute"))
        .unwrap_or(raw_ref)
        .trim();
    trimmed.to_string()
}

/// Infers canonical `resource_type` from a resource ARM/scope path or rule ID prefix when absent.
pub fn infer_resource_type_from_ref(resource_ref: &str, rule_id: &str) -> String {
    let r = resource_ref
        .trim()
        .strip_prefix("resource:")
        .unwrap_or(resource_ref.trim())
        .to_ascii_lowercase();
    if r.contains("/virtualmachinescalesets/") {
        return "compute.vm-scale-set".to_string();
    }
    if r.contains("/virtualmachines/") && r.contains("/extensions/") {
        return "compute.vm-extension".to_string();
    }
    if r.contains("/virtualmachines/") {
        return "compute.vm".to_string();
    }
    if r.contains("/managedclusters/") {
        return "kubernetes-cluster".to_string();
    }
    if r.contains("/registries/") && r.contains("containerregistry") {
        return "container-registry".to_string();
    }
    if r.contains("/networksecuritygroups/") {
        return "network.nsg".to_string();
    }
    if r.contains("/networkinterfaces/") {
        return "network.interface".to_string();
    }
    if r.contains("/virtualnetworks/") && r.contains("/subnets/") {
        return "network.subnet".to_string();
    }
    if r.contains("/virtualnetworks/") {
        return "network.vnet".to_string();
    }
    if r.contains("/publicipaddresses/") {
        return "network.public-ip".to_string();
    }
    if r.contains("/privateendpoints/") {
        return "network.private-endpoint".to_string();
    }
    if r.contains("/privatednszones/") {
        return "network.private-dns-zone".to_string();
    }
    if r.contains("/loadbalancers/") {
        return "network.load-balancer".to_string();
    }
    if r.contains("/natgateways/") {
        return "network.nat-gateway".to_string();
    }
    if r.contains("/routetables/") {
        return "network.route-table".to_string();
    }
    if r.contains("/bastionhosts/") {
        return "network.bastion-host".to_string();
    }
    if r.contains("/azurefirewalls/") {
        return "network.firewall".to_string();
    }
    if r.contains("/firewallpolicies/") {
        return "network.firewall-policy".to_string();
    }
    if r.contains("/vaults/") {
        return "secret-store".to_string();
    }
    if r.contains("/storageaccounts/") {
        return "object-storage".to_string();
    }
    if r.contains("/flexibleservers/") {
        return "postgresql-server".to_string();
    }
    if r.contains("/disks/") {
        return "disk".to_string();
    }
    if r.contains("/containerapps/") {
        return "compute.container-app".to_string();
    }
    if r.contains("/managedenvironments/") {
        return "compute.container-app-environment".to_string();
    }
    if r.contains("/jobs/") {
        return "compute.container-app-job".to_string();
    }
    if r.contains("/workspaces/") && r.contains("operationalinsights") {
        return "observability.log-workspace".to_string();
    }
    if r.contains("/components/") && r.contains("microsoft.insights") {
        return "observability.application-insights".to_string();
    }
    if r.contains("/datacollectionrules/") {
        return "observability.data-collection-rule".to_string();
    }
    if r.contains("/actiongroups/") {
        return "observability.action-group".to_string();
    }
    if r.contains("/userassignedidentities/") {
        return "managed-identity".to_string();
    }
    if r.contains("/roleassignments/") {
        return "authorization.role-assignment".to_string();
    }
    if r.contains("/serverfarms/") {
        return "app-service-plan".to_string();
    }
    if r.contains("/staticsites/") {
        return "static-web-app".to_string();
    }
    if r.contains("/sites/") && r.contains("microsoft.web") {
        return "compute.function".to_string();
    }
    if r.contains("microsoft.eventhub/namespaces/") {
        return "event-hub".to_string();
    }
    if r.contains("microsoft.apimanagement/service/") {
        return "api-gateway".to_string();
    }
    if r.contains("microsoft.cognitiveservices/accounts/") {
        return "llm-endpoint".to_string();
    }
    if !r.contains("/providers/")
        && (r.contains("/resource-group/") || r.contains("/resourcegroups/"))
    {
        return "resource-group".to_string();
    }
    if !r.contains("/providers/")
        && !r.contains("/resource-group/")
        && !r.contains("/resourcegroups/")
        && (r.contains("/subscription/") || r.starts_with("/subscriptions/") || r.starts_with("subscription/"))
    {
        return "subscription".to_string();
    }
    let rl = rule_id
        .trim()
        .strip_prefix("rule:")
        .unwrap_or(rule_id.trim())
        .to_ascii_lowercase();
    if rl.starts_with("compute.vm-scale-set.") {
        return "compute.vm-scale-set".to_string();
    }
    if rl.starts_with("compute.vm.") {
        return "compute.vm".to_string();
    }
    if rl.starts_with("compute.container-app-job.") {
        return "compute.container-app-job".to_string();
    }
    if rl.starts_with("compute.container-app.") {
        return "compute.container-app".to_string();
    }
    if rl.starts_with("disk.") {
        return "disk".to_string();
    }
    if rl.starts_with("network.nsg.") {
        return "network.nsg".to_string();
    }
    if rl.starts_with("network.interface.") {
        return "network.interface".to_string();
    }
    if rl.starts_with("network.vnet.") {
        return "network.vnet".to_string();
    }
    if rl.starts_with("security.key-vault.") || rl.starts_with("secret-store.") {
        return "secret-store".to_string();
    }
    if rl.starts_with("resource-group.") || rl.starts_with("rg.") {
        return "resource-group".to_string();
    }
    if rl.starts_with("object-storage.") || rl.starts_with("storage.") {
        return "object-storage".to_string();
    }
    if rl.starts_with("kubernetes-cluster.") || rl.starts_with("aks.") {
        return "kubernetes-cluster".to_string();
    }
    String::new()
}

pub fn collector_status_label_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "disabled" => "비활성",
        "enabled" | "active" | "completed" | "ok" | "running" => "정상 활성",
        "degraded" | "partial" => "부분 수집",
        "unconfigured" | "missing" | "" => "미설정",
        "failed" | "error" => "오류",
        _ => "확인 필요",
    }
}

pub fn source_label_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "focus-cost-export" => "Azure 비용 수집기",
        "postgres-llm-invocation" => "AI 호출 기록",
        "postgres-direct" => "실시간 운영 기록",
        "cost-observation" => "비용 관측 기록",
        "audit_log" => "감사 기록",
        _ => "운영 기록",
    }
}

pub(super) fn short_utc_axis_label(iso: &str, same_day: bool) -> String {
    if iso.len() >= 19 && iso.is_ascii() {
        if same_day {
            iso[11..19].to_string()
        } else {
            format!("{} {}", &iso[5..10], &iso[11..16])
        }
    } else {
        iso.to_string()
    }
}

pub(super) fn encode_item_param(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 12);
    for b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

/// Resolves the canonical cross-domain deep-link `(panel, item_id, href)` for an audit timeline record.
pub fn resolve_audit_deep_link(
    seq: i64,
    approval_id: Option<&str>,
    correlation_id: &str,
    series: &str,
    action_kind: &str,
) -> (&'static str, String, String) {
    if let Some(aid) = approval_id.map(str::trim).filter(|v| !v.is_empty()) {
        let link = format!("/operations/hil-queue?item={}", encode_item_param(aid));
        return ("hil-queue", aid.to_string(), link);
    }
    let corr = correlation_id.trim();
    let kind_lc = action_kind.trim().to_ascii_lowercase();
    if !corr.is_empty()
        && (series == "sre" || kind_lc.contains("incident") || kind_lc.contains("anomaly"))
    {
        let link = format!("/operations/incidents?item={}", encode_item_param(corr));
        return ("incidents", corr.to_string(), link);
    }
    if !corr.is_empty() && (kind_lc.contains("trace") || kind_lc.contains("workflow")) {
        let link = format!("/evidence/trace?item={}", encode_item_param(corr));
        return ("trace", corr.to_string(), link);
    }
    let audit_item_id = format!("audit:{seq}");
    let link = format!("/evidence/audit?item={}", encode_item_param(&audit_item_id));
    ("audit", audit_item_id, link)
}

pub(super) fn vertical_label_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "resilience" => "복원력",
        "change_safety" | "change-safety" => "변경 안전",
        "cost_governance" | "cost-governance" => "비용 거버넌스",
        _ => "미귀속",
    }
}

pub(super) fn severity_label_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => "치명",
        "high" => "높음",
        "medium" => "보통",
        "low" => "낮음",
        _ => "보통",
    }
}

pub(super) fn status_label_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "in_progress" | "open" | "active" => "진행 중",
        "resolved" => "해결 완료",
        "closed" => "종료됨",
        "published" => "게시됨",
        "recorded" => "기록됨",
        _ => "관측 중",
    }
}

pub fn resource_type_label_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix("resource:").unwrap_or(trimmed);
    let low_raw = stripped.to_ascii_lowercase();
    let normalized = if low_raw.starts_with("scope-")
        || low_raw.contains("/providers/")
        || low_raw.contains("/resource-group/")
        || low_raw.contains("/resourcegroups/")
        || low_raw.starts_with("/subscriptions/")
        || low_raw.contains("/subscription/")
    {
        let inferred = infer_resource_type_from_ref(stripped, "");
        if inferred.is_empty() {
            "resource".to_string()
        } else {
            inferred
        }
    } else {
        stripped.to_string()
    };
    let key = normalized.trim().to_ascii_lowercase().replace(' ', "-");
    match key.as_str() {
        "subscription" | "microsoft.resources/subscriptions" => "Azure 구독".to_string(),
        "resource-group" | "microsoft.resources/resourcegroups" => "리소스 그룹".to_string(),
        "kubernetes-cluster" | "microsoft.containerservice/managedclusters" => {
            "Kubernetes 클러스터".to_string()
        }
        "kubernetes-node-pool" => "AKS 노드 풀".to_string(),
        "compute.vm-scale-set" | "vm-scale-set" | "microsoft.compute/virtualmachinescalesets" => {
            "가상 머신 확장 집합".to_string()
        }
        "compute.vm"
        | "virtual-machine"
        | "virtualmachine"
        | "microsoft.compute/virtualmachines" => "가상 머신".to_string(),
        "compute.vm-extension" | "microsoft.compute/virtualmachines/extensions" => {
            "가상 머신 확장".to_string()
        }
        "compute.container-app" | "microsoft.app/containerapps" => "컨테이너 앱".to_string(),
        "compute.container-app-job" | "microsoft.app/jobs" => "컨테이너 앱 작업".to_string(),
        "compute.container-app-environment" | "microsoft.app/managedenvironments" => {
            "컨테이너 앱 환경".to_string()
        }
        "compute.function" | "microsoft.web/sites" => "함수 앱".to_string(),
        "container-registry" | "microsoft.containerregistry/registries" => {
            "컨테이너 레지스트리".to_string()
        }
        "postgresql-server" | "microsoft.dbforpostgresql/flexibleservers" => {
            "PostgreSQL 서버".to_string()
        }
        "secret-store" | "microsoft.keyvault/vaults" => "키 자격 증명 모음".to_string(),
        "object-storage" | "storage.account" | "microsoft.storage/storageaccounts" => {
            "스토리지 계정".to_string()
        }
        "disk" | "microsoft.compute/disks" => "관리 디스크".to_string(),
        "network.nsg" | "microsoft.network/networksecuritygroups" => {
            "네트워크 보안 그룹".to_string()
        }
        "network.vnet" | "microsoft.network/virtualnetworks" => "가상 네트워크".to_string(),
        "network.subnet" | "microsoft.network/virtualnetworks/subnets" => "서브넷".to_string(),
        "network.interface" | "microsoft.network/networkinterfaces" => {
            "네트워크 인터페이스".to_string()
        }
        "network.public-ip" | "microsoft.network/publicipaddresses" => "공용 IP 주소".to_string(),
        "network.private-endpoint" | "microsoft.network/privateendpoints" => {
            "프라이빗 엔드포인트".to_string()
        }
        "network.private-dns-zone" | "network.dns-zone" | "microsoft.network/privatednszones" => {
            "DNS 영역".to_string()
        }
        "network.nat-gateway" | "microsoft.network/natgateways" => "NAT 게이트웨이".to_string(),
        "network.load-balancer" | "microsoft.network/loadbalancers" => {
            "부하 분산 장치".to_string()
        }
        "network.bastion-host" | "microsoft.network/bastionhosts" => "Bastion 호스트".to_string(),
        "network.route-table" | "microsoft.network/routetables" => "라우팅 테이블".to_string(),
        "network.firewall" | "microsoft.network/azurefirewalls" => "방화벽".to_string(),
        "network.firewall-policy" | "microsoft.network/firewallpolicies" => {
            "방화벽 정책".to_string()
        }
        "api-gateway" | "microsoft.apimanagement/service" => "API 게이트웨이".to_string(),
        "event-hub" | "microsoft.eventhub/namespaces" => "이벤트 허브".to_string(),
        "static-web-app" | "microsoft.web/staticsites" => "정적 웹 앱".to_string(),
        "app-service-plan" | "microsoft.web/serverfarms" => "App Service 플랜".to_string(),
        "ai-agent" | "workload-agent" | "llm-agent" => "AI 에이전트".to_string(),
        "self-hosted-llm-endpoint" => "자체 호스팅 LLM (GPU)".to_string(),
        "llm-endpoint" | "microsoft.cognitiveservices/accounts" => {
            "AI 모델 엔드포인트".to_string()
        }
        "llm-model-deployment" => "AI 모델 배포".to_string(),
        "ai-project" => "AI Foundry 프로젝트".to_string(),
        "managed-identity" | "microsoft.managedidentity/userassignedidentities" => {
            "관리 ID".to_string()
        }
        "authorization.role-assignment" | "microsoft.authorization/roleassignments" => {
            "역할 할당".to_string()
        }
        "log-workspace"
        | "observability.log-workspace"
        | "microsoft.operationalinsights/workspaces" => "로그 분석 작업 영역".to_string(),
        "application-insights"
        | "observability.application-insights"
        | "microsoft.insights/components" => "앱 성능 모니터링".to_string(),
        "data-collection-rule"
        | "observability.data-collection-rule"
        | "microsoft.insights/datacollectionrules" => "데이터 수집 규칙".to_string(),
        "anomaly-alert-rule"
        | "action-group"
        | "observability.action-group"
        | "microsoft.insights/actiongroups" => "알림 작업 그룹".to_string(),
        "resource" | "azure.resource" => "운영 리소스".to_string(),
        "rule" => "운영 규칙".to_string(),
        "policyartifact" => "정책 규칙".to_string(),
        "actiontype" => "운영 조치 유형".to_string(),
        "frameworkcontrol" => "거버넌스 통제 항목".to_string(),
        "benchmarkvalidation" => "복구 검증".to_string(),
        _ => {
            if key.starts_with("compute.") {
                "컴퓨트 리소스".to_string()
            } else if key.starts_with("network.") {
                "네트워크 리소스".to_string()
            } else if key.is_empty() {
                "운영 리소스".to_string()
            } else {
                normalized.trim().to_string()
            }
        }
    }
}

/// Maps canonical FDAI `resource_type`, Azure `provider_type`, and ontology `object_type`
/// to an exact, verified `/azure-icons/*.svg` asset path without substring collisions.
#[must_use]
pub fn resource_icon_for(
    resource_type: &str,
    provider_type: &str,
    object_type: &str,
) -> &'static str {
    let rt = resource_type.trim().to_ascii_lowercase();
    let pt = provider_type.trim().to_ascii_lowercase();
    let ot = object_type.trim().to_ascii_lowercase();

    // 1. Exact canonical `resource_type` matches (highest specificity, zero collision)
    match rt.as_str() {
        "subscription" => return "/azure-icons/subscriptions.svg",
        "resource-group" => return "/azure-icons/resource-groups.svg",
        "authorization.role-assignment" => return "/azure-icons/users.svg",
        "managed-identity" => return "/azure-icons/managed-identity.svg",
        "kubernetes-cluster" | "kubernetes-node-pool" => {
            return "/azure-icons/kubernetes-services.svg"
        }
        "container-registry" => return "/azure-icons/container-registry.svg",
        "compute.container-app"
        | "compute.container-app-job"
        | "compute.container-app-environment"
        | "managed-certificate" => return "/azure-icons/container-apps.svg",
        "compute.vm-scale-set" => return "/azure-icons/vm-scale-sets.svg",
        "compute.vm"
        | "compute.vm-extension"
        | "compute.vm-run-command"
        | "compute.vm-shutdown-schedule"
        | "compute.image"
        | "compute.image-gallery"
        | "compute.gallery-image"
        | "compute.gallery-image-version" => return "/azure-icons/virtual-machine.svg",
        "disk" => return "/azure-icons/disks.svg",
        "object-storage" => return "/azure-icons/storage-account.svg",
        "postgresql-server" => return "/azure-icons/postgresql.svg",
        "secret-store" => return "/azure-icons/key-vault.svg",
        "network.nsg" => return "/azure-icons/network-security-group.svg",
        "network.vnet" => return "/azure-icons/virtual-network.svg",
        "network.subnet" => return "/azure-icons/subnet.svg",
        "network.interface" => return "/azure-icons/network-interface.svg",
        "network.public-ip" => return "/azure-icons/public-ip.svg",
        "network.private-endpoint" => return "/azure-icons/private-endpoint.svg",
        "network.private-dns-zone"
        | "network.private-dns-zone-link"
        | "network.private-dns-zone-group"
        | "network.dns-zone"
        | "network.registered-domain" => return "/azure-icons/dns-zones.svg",
        "network.nat-gateway" => return "/azure-icons/nat.svg",
        "network.load-balancer" => return "/azure-icons/load-balancer.svg",
        "network.bastion-host" => return "/azure-icons/bastion.svg",
        "network.route-table" => return "/azure-icons/route-table.svg",
        "network.firewall" => return "/azure-icons/firewall.svg",
        "network.firewall-policy" => return "/azure-icons/waf-policy.svg",
        "api-gateway" => return "/azure-icons/api-management-services.svg",
        "event-hub" => return "/azure-icons/event-hubs.svg",
        "static-web-app" => return "/azure-icons/static-web-app.svg",
        "app-service-plan" => return "/azure-icons/app-service-plans.svg",
        "compute.function" => return "/azure-icons/function-apps.svg",
        "workflow.logic-app" => return "/azure-icons/logic-apps.svg",
        "llm-endpoint" | "llm-model-deployment" => return "/azure-icons/azure-openai.svg",
        "ai-project" | "managed-sre-agent" => return "/azure-icons/ai-foundry.svg",
        "data-collection-rule" => return "/azure-icons/data-collection-rules.svg",
        "anomaly-alert-rule" | "action-group" => return "/azure-icons/alerts.svg",
        "communication-service" | "email-service" | "email-domain" => {
            return "/azure-icons/communication-services.svg"
        }
        "log-workspace" | "application-insights" | "observability.network-monitor" => {
            return "/azure-icons/monitor.svg"
        }
        _ => {}
    }

    // 2. Azure provider type / resource ID matching (ordered from most specific to general)
    let combined = format!("{pt} {rt}");
    if combined.contains("microsoft.resources/subscriptions") {
        "/azure-icons/subscriptions.svg"
    } else if combined.contains("microsoft.resources/resourcegroups")
        || combined.contains("resource-group")
    {
        "/azure-icons/resource-groups.svg"
    } else if combined.contains("microsoft.authorization/roleassignments")
        || combined.contains("role-assignment")
    {
        "/azure-icons/users.svg"
    } else if combined.contains("microsoft.managedidentity")
        || combined.contains("managed-identity")
    {
        "/azure-icons/managed-identity.svg"
    } else if combined.contains("microsoft.containerservice")
        || combined.contains("kubernetes")
        || combined.contains("managedcluster")
    {
        "/azure-icons/kubernetes-services.svg"
    } else if combined.contains("microsoft.containerregistry")
        || combined.contains("container-registry")
    {
        "/azure-icons/container-registry.svg"
    } else if combined.contains("microsoft.app/agents")
        || combined.contains("ai-agent")
        || combined.contains("workload-agent")
        || combined.contains("llm-agent")
        || combined.contains("self-hosted-llm-endpoint")
        || combined.contains("accounts/projects")
        || combined.contains("ai-foundry")
    {
        "/azure-icons/ai-foundry.svg"
    } else if combined.contains("microsoft.app/")
        || combined.contains("container-app")
        || combined.contains("containerapp")
    {
        "/azure-icons/container-apps.svg"
    } else if combined.contains("virtualmachinescal")
        || combined.contains("vm-scale-set")
        || combined.contains("vmss")
    {
        "/azure-icons/vm-scale-sets.svg"
    } else if combined.contains("microsoft.compute/snapshots") || combined.contains("disk-snapshot")
    {
        "/azure-icons/disk-snapshots.svg"
    } else if combined.contains("microsoft.compute/disks") {
        "/azure-icons/disks.svg"
    } else if combined.contains("microsoft.compute/") || combined.contains("virtualmachine") {
        "/azure-icons/virtual-machine.svg"
    } else if combined.contains("microsoft.dbforpostgresql") || combined.contains("postgres") {
        "/azure-icons/postgresql.svg"
    } else if combined.contains("microsoft.dbformysql") || combined.contains("mysql") {
        "/azure-icons/mysql-server.svg"
    } else if combined.contains("microsoft.sql/servers/databases")
        || combined.contains("microsoft.sql/managedinstances")
    {
        "/azure-icons/sql-database.svg"
    } else if combined.contains("microsoft.sql/servers") {
        "/azure-icons/sql-server.svg"
    } else if combined.contains("microsoft.documentdb") || combined.contains("cosmos") {
        "/azure-icons/cosmos-db.svg"
    } else if combined.contains("microsoft.cache") || combined.contains("redis") {
        "/azure-icons/cache-redis.svg"
    } else if combined.contains("microsoft.keyvault") || combined.contains("key-vault") {
        "/azure-icons/key-vault.svg"
    } else if combined.contains("microsoft.network/networksecuritygroups")
        || combined.contains("nsg")
    {
        "/azure-icons/network-security-group.svg"
    } else if combined.contains("microsoft.network/firewallpolicies")
        || combined.contains("wafpolic")
        || combined.contains("ddosprotection")
    {
        "/azure-icons/waf-policy.svg"
    } else if combined.contains("microsoft.network/azurefirewalls") || combined.contains("firewall")
    {
        "/azure-icons/firewall.svg"
    } else if combined.contains("microsoft.network/dnsresolvers") {
        "/azure-icons/dns-private-resolver.svg"
    } else if combined.contains("privatednszone")
        || combined.contains("dnszone")
        || combined.contains("domainregistration")
    {
        "/azure-icons/dns-zones.svg"
    } else if combined.contains("microsoft.network/privateendpoints")
        || combined.contains("private-endpoint")
    {
        "/azure-icons/private-endpoint.svg"
    } else if combined.contains("microsoft.network/publicipaddresses")
        || combined.contains("public-ip")
    {
        "/azure-icons/public-ip.svg"
    } else if combined.contains("microsoft.network/virtualnetworks/subnets")
        || combined.contains("subnet")
    {
        "/azure-icons/subnet.svg"
    } else if combined.contains("microsoft.network/virtualnetworkgateways")
        || combined.contains("vpngateway")
        || combined.contains("expressroutegateway")
    {
        "/azure-icons/virtual-network-gateway.svg"
    } else if combined.contains("microsoft.network/expressroute") {
        "/azure-icons/expressroute-circuit.svg"
    } else if combined.contains("microsoft.network/virtualhubs") {
        "/azure-icons/virtual-hub.svg"
    } else if combined.contains("microsoft.network/virtualwans") {
        "/azure-icons/virtual-wan.svg"
    } else if combined.contains("microsoft.network/virtualnetworks") {
        "/azure-icons/virtual-network.svg"
    } else if combined.contains("microsoft.network/natgateways") || combined.contains("nat-gateway")
    {
        "/azure-icons/nat.svg"
    } else if combined.contains("microsoft.network/loadbalancers")
        || combined.contains("load-balancer")
    {
        "/azure-icons/load-balancer.svg"
    } else if combined.contains("microsoft.network/bastionhosts") || combined.contains("bastion") {
        "/azure-icons/bastion.svg"
    } else if combined.contains("microsoft.network/routetables") || combined.contains("route-table")
    {
        "/azure-icons/route-table.svg"
    } else if combined.contains("microsoft.network/networkinterfaces")
        || combined.contains("network.interface")
    {
        "/azure-icons/network-interface.svg"
    } else if combined.contains("microsoft.network/applicationgateways") {
        "/azure-icons/application-gateway.svg"
    } else if combined.contains("microsoft.apimanagement") {
        "/azure-icons/api-management-services.svg"
    } else if combined.contains("microsoft.eventhub") {
        "/azure-icons/event-hubs.svg"
    } else if combined.contains("microsoft.eventgrid") {
        "/azure-icons/event-grid-topics.svg"
    } else if combined.contains("microsoft.servicebus") {
        "/azure-icons/service-bus.svg"
    } else if combined.contains("microsoft.web/staticsites") {
        "/azure-icons/static-web-app.svg"
    } else if combined.contains("microsoft.web/serverfarms") {
        "/azure-icons/app-service-plans.svg"
    } else if combined.contains("microsoft.web/sites") {
        "/azure-icons/function-apps.svg"
    } else if combined.contains("microsoft.logic/workflows") {
        "/azure-icons/logic-apps.svg"
    } else if combined.contains("microsoft.storage") || combined.contains("netapp") {
        "/azure-icons/storage-account.svg"
    } else if combined.contains("microsoft.cognitiveservices")
        || combined.contains("machinelearningservices")
    {
        "/azure-icons/azure-openai.svg"
    } else if combined.contains("microsoft.communication") {
        "/azure-icons/communication-services.svg"
    } else if combined.contains("microsoft.dashboard/grafana") {
        "/azure-icons/managed-grafana.svg"
    } else if combined.contains("datacollectionrules")
        || combined.contains("datacollectionendpoints")
    {
        "/azure-icons/data-collection-rules.svg"
    } else if combined.contains("alertsmanagement")
        || combined.contains("actiongroups")
        || combined.contains("metricalerts")
        || combined.contains("activitylogalerts")
        || combined.contains("scheduledqueryrules")
    {
        "/azure-icons/alerts.svg"
    } else if combined.contains("microsoft.insights")
        || combined.contains("microsoft.operationalinsights")
        || combined.contains("microsoft.monitor")
    {
        "/azure-icons/monitor.svg"
    } else if ot == "rule"
        || ot == "policyartifact"
        || ot == "framework"
        || ot == "frameworkcontrol"
        || ot == "controlobjective"
        || ot == "ruleobjectivebinding"
    {
        "/azure-icons/waf-policy.svg"
    } else if ot == "signaltype" || ot == "diagnosticmechanism" || ot == "benchmarkvalidation" {
        "/azure-icons/alerts.svg"
    } else if ot == "resourceclass"
        || ot == "resourcetype"
        || ot == "property"
        || ot == "actiontype"
        || ot == "reviewcase"
        || ot == "reviewcheck"
    {
        "/azure-icons/resource-graph.svg"
    } else {
        "/azure-icons/monitor.svg"
    }
}

pub(super) fn resource_category_for(
    resource_type: &str,
    provider_type: &str,
    object_type: &str,
) -> &'static str {
    let low = format!(
        "{} {} {}",
        resource_type.to_ascii_lowercase(),
        provider_type.to_ascii_lowercase(),
        object_type.to_ascii_lowercase()
    );
    if low.contains("ai-agent") || low.contains("workload-agent") || low.contains("llm-agent") {
        return "agent";
    }
    let is_vm_ext = low.contains("/extensions") || low.contains("vm-extension");
    if !is_vm_ext
        && (low.contains("virtualmachine")
            || low.contains("virtual-machine")
            || low.contains("compute.vm")
            || low.contains("vm-scale-set")
            || low.contains("vmss"))
    {
        "vm"
    } else if low.contains("kubernetes")
        || low.contains("managedcluster")
        || low.contains("aks")
        || low.contains("container")
    {
        "aks"
    } else if low.contains("postgres")
        || low.contains("redis")
        || low.contains("sql")
        || low.contains("database")
        || low.contains("cosmos")
    {
        "db"
    } else if low.contains("network")
        || low.contains("nsg")
        || low.contains("vnet")
        || low.contains("subnet")
        || low.contains("dns")
        || low.contains("gateway")
        || low.contains("public-ip")
        || low.contains("private-endpoint")
    {
        "network"
    } else if low.contains("keyvault")
        || low.contains("key-vault")
        || low.contains("identity")
        || low.contains("authorization")
        || low.contains("role")
        || low.contains("policy")
        || low.contains("frameworkcontrol")
        || low.contains("security")
    {
        "security"
    } else if low.contains("storage") || low.contains("disk") {
        "storage"
    } else if low.contains("monitor")
        || low.contains("insights")
        || low.contains("loganalytics")
        || low.contains("operationalinsights")
        || low.contains("costmanagement")
        || low.contains("diagnostic")
        || low.contains("alert")
    {
        "telemetry"
    } else {
        "other"
    }
}

/// Canonical SQL expression extracting the effective lowercase resource lifecycle state
/// across `provisioningState`, `state`, `status`, and boolean `enabled` fields.
#[must_use]
pub const fn effective_resource_state_sql() -> &'static str {
    "LOWER(COALESCE(\
     NULLIF(properties->'properties'->'properties'->>'provisioningState', ''), \
     NULLIF(properties->'properties'->'properties'->>'state', ''), \
     NULLIF(properties->'properties'->>'state', ''), \
     NULLIF(properties->'properties'->>'provisioningState', ''), \
     NULLIF(properties->>'provisioningState', ''), \
     NULLIF(properties->>'status', ''), \
     CASE \
       WHEN LOWER(COALESCE(properties->'properties'->'properties'->>'enabled', '')) = 'true' THEN 'enabled' \
       WHEN LOWER(COALESCE(properties->'properties'->'properties'->>'enabled', '')) = 'false' THEN 'disabled' \
       ELSE '' \
     END))"
}

/// Canonical SQL predicate matching stateless Azure ARM resources whose schema does not emit
/// `provisioningState` yet whose Resource Graph properties have been collected in full.
#[must_use]
pub const fn stateless_arm_collected_sql() -> &'static str {
    "(object_type = 'Resource' \
     AND (LOWER(COALESCE(properties->>'type', '')) IN (\
       'authorization.role-assignment', 'managed-identity', 'static-web-app', \
       'network.dns-zone', 'action-group', 'subscription', 'resource-group'\
     ) \
     OR COALESCE(properties->>'type', '') ILIKE '%role-assignment%' \
     OR COALESCE(properties->>'type', '') ILIKE '%managed-identity%') \
     AND properties->'properties' IS NOT NULL \
     AND properties->'properties' <> '{}'::jsonb)"
}

/// Returns `true` when `resource_type` is an Azure ARM stateless type that never exposes
/// `provisioningState` in ARM schemas.
#[must_use]
pub fn is_stateless_arm_resource_type(resource_type: &str) -> bool {
    let rt = resource_type.trim().to_ascii_lowercase();
    matches!(
        rt.as_str(),
        "authorization.role-assignment"
            | "managed-identity"
            | "static-web-app"
            | "network.dns-zone"
            | "action-group"
            | "subscription"
            | "resource-group"
    ) || rt.contains("role-assignment")
        || rt.contains("managed-identity")
}

pub fn classify_resource_status(
    object_type: &str,
    resource_type: &str,
    prov_state: &str,
) -> (&'static str, &'static str, &'static str) {
    let ps = prov_state.trim().to_ascii_lowercase();
    let rt = resource_type.to_ascii_lowercase();
    if matches!(ps.as_str(), "failed" | "degraded" | "unhealthy") {
        ("sre", "SRE 주의", "tone-sre")
    } else if matches!(ps.as_str(), "stopped" | "deallocated" | "disabled") {
        ("stopped", "중지됨", "tone-neutral")
    } else if matches!(
        ps.as_str(),
        "noncompliant" | "violated" | "exposed" | "quarantined" | "alert"
    ) {
        ("sec", "보안 이상", "tone-sec")
    } else if matches!(
        ps.as_str(),
        "succeeded" | "running" | "active" | "enabled" | "ready"
    ) {
        ("live", "정상 관측", "tone-live")
    } else if object_type.eq_ignore_ascii_case("Resource") && ps.is_empty() {
        if is_stateless_arm_resource_type(&rt) {
            ("live", "정상 관측", "tone-live")
        } else {
            ("neutral", "상태 미수집", "tone-neutral")
        }
    } else {
        ("live", "정상 관측", "tone-live")
    }
}

/// Builds a safe SQL WHERE clause for `ontology_resource` filtering using
/// `pg_quote_literal` and `quote_like_contains` exclusively.
#[must_use]
pub fn build_resource_where_sql(filter: &ResourceFilter<'_>) -> String {
    let mut clauses: Vec<String> = Vec::new();

    let sub = filter.subscription.trim();
    if !sub.is_empty() && !sub.eq_ignore_ascii_case("all") {
        let q_exact = pg_quote_literal(sub);
        let q_like = quote_like_contains(sub);
        let scope_hash = subscription_scope_hash(sub);
        let q_scope_exact = pg_quote_literal(&scope_hash);
        let q_scope_like = quote_like_contains(&scope_hash);
        clauses.push(format!(
            "(COALESCE(properties->>'subscription_id', '') = {q_exact} \
             OR COALESCE(properties->'properties'->>'subscriptionId', '') = {q_exact} \
             OR id = {q_scope_exact} \
             OR id ILIKE {q_scope_like} ESCAPE '\\' \
             OR COALESCE(properties->'properties'->>'resourceGroup', '') ILIKE {q_like} ESCAPE '\\' \
             OR id ILIKE {q_like} ESCAPE '\\')"
        ));
    }

    if let Some(rg) = filter
        .resource_group
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        let q_exact = pg_quote_literal(rg);
        let q_like = quote_like_contains(rg);
        clauses.push(format!(
            "(LOWER(COALESCE(properties->'properties'->>'resourceGroup', properties->>'resource_group', '')) = LOWER({q_exact}) \
             OR COALESCE(properties->'properties'->>'resourceGroup', '') ILIKE {q_like} ESCAPE '\\' \
             OR COALESCE(properties->>'resource_group', '') ILIKE {q_like} ESCAPE '\\' \
             OR id ILIKE {q_like} ESCAPE '\\')"
        ));
    }

    if let Some(env_val) = filter
        .env
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        clauses.push(resource_env_clause(env_val));
    }

    if let Some(tag_val) = filter
        .tag
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        clauses.push(resource_tag_clause(tag_val));
    }

    let rtype = filter.resource_type.trim();
    if !rtype.is_empty() && !rtype.eq_ignore_ascii_case("all") {
        clauses.push(resource_type_clause(rtype));
    }

    let status = filter.status.trim();
    if !status.is_empty() && !status.eq_ignore_ascii_case("all") {
        let eff_state = effective_resource_state_sql();
        let stateless_ok = stateless_arm_collected_sql();
        let sec_cond = format!(
            "({eff_state} IN ('noncompliant', 'violated', 'exposed', 'quarantined', 'alert'))"
        );
        match status.to_ascii_lowercase().as_str() {
            "sre" | "failed" | "degraded" | "unhealthy" => clauses.push(format!(
                "{eff_state} IN ('failed', 'degraded', 'unhealthy')"
            )),
            "stopped" | "disabled" | "deallocated" => clauses.push(format!(
                "{eff_state} IN ('stopped', 'deallocated', 'disabled')"
            )),
            "sec" => clauses.push(sec_cond),
            "neutral" | "uncollected" | "unobserved" | "delayed" => clauses.push(format!(
                "(object_type = 'Resource' \
                 AND {eff_state} = '' \
                 AND NOT {stateless_ok})"
            )),
            "live" | "healthy" | "succeeded" => clauses.push(format!(
                "({eff_state} IN ('succeeded', 'running', 'active', 'enabled', 'ready') \
                 OR ({eff_state} = '' AND {stateless_ok}) \
                 OR ({eff_state} NOT IN ('', 'failed', 'degraded', 'unhealthy', 'stopped', 'deallocated', 'disabled', 'noncompliant', 'violated', 'exposed', 'quarantined', 'alert')))"
            )),
            _ => {}
        }
    }

    if let Some(q) = filter.search.map(str::trim).filter(|s| !s.is_empty()) {
        let mut free_tokens: Vec<&str> = Vec::new();
        for raw_tok in q.split_whitespace().take(MAX_SEARCH_TOKENS) {
            if let Some(clause) = parse_structured_search_token(raw_tok) {
                clauses.push(clause);
            } else {
                free_tokens.push(raw_tok);
            }
        }
        for ft in free_tokens {
            let expanded = expand_resource_search_aliases(ft);
            if expanded.len() <= 1 {
                clauses.push(resource_freetext_clause(ft));
            } else {
                let mut or_parts = Vec::with_capacity(expanded.len());
                for term in &expanded {
                    or_parts.push(resource_freetext_clause(term));
                }
                clauses.push(format!("({})", or_parts.join(" OR ")));
            }
        }
    }

    if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    }
}

pub(crate) const MAX_SEARCH_TOKENS: usize = 8;

/// Expands Korean resource-type search terms to canonical English aliases.
pub(crate) fn expand_resource_search_aliases(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut terms = vec![trimmed.to_string()];
    let low = trimmed.to_lowercase();
    const KO_ALIASES: &[(&str, &[&str])] = &[
        (
            "가상머신",
            &["virtualmachine", "virtual-machine", "compute.vm", "vm"],
        ),
        ("쿠버네티스", &["kubernetes", "aks", "managedclusters"]),
        ("키볼트", &["keyvault", "key-vault", "vault"]),
        ("스토리지", &["storage", "object-storage", "blob"]),
        ("리소스그룹", &["resource-group", "resourcegroup"]),
        ("방화벽", &["firewall", "waf"]),
        ("데이터베이스", &["postgres", "sql", "cosmos", "database"]),
        ("네트워크", &["vnet", "virtualnetwork", "network", "nsg"]),
        ("디스크", &["disk", "disks"]),
        ("에이전트", &["ai-agent", "workload-agent", "llm-agent", "agent"]),
        ("오픈웨이트", &["self-hosted-llm-endpoint", "vllm", "ollama", "sglang", "gpu"]),
    ];
    for (ko, ens) in KO_ALIASES {
        if low.contains(ko) {
            for &en in *ens {
                if !terms.iter().any(|t| t.eq_ignore_ascii_case(en)) {
                    terms.push(en.to_string());
                }
            }
        }
    }
    terms
}

/// Extracts Azure resource group name from an ARM resource ID when JSONB fields omit it.
pub(crate) fn extract_rg_from_arm_id(id: &str) -> Option<String> {
    let parts: Vec<&str> = id.split('/').collect();
    for pair in parts.windows(2) {
        if pair[0].eq_ignore_ascii_case("resourcegroups") && !pair[1].trim().is_empty() {
            return Some(pair[1].trim().to_string());
        }
    }
    None
}

/// Redacts sensitive key names and secret/token/SAS values in Azure tags before returning JSON.
pub(crate) fn sanitize_resource_tags(raw: &Value) -> Value {
    const MAX_TAGS: usize = 24;
    const MAX_VAL_CHARS: usize = 96;
    const SENSITIVE_KEY_MARKERS: &[&str] = &[
        "secret",
        "password",
        "passwd",
        "token",
        "apikey",
        "api_key",
        "api-key",
        "private_key",
        "privatekey",
        "connectionstring",
        "connstr",
        "sas",
        "credential",
        "access_key",
        "accesskey",
        "bearer",
    ];
    let Some(map) = raw.as_object() else {
        return json!({});
    };
    let mut out = serde_json::Map::new();
    for (k, v) in map.iter().take(MAX_TAGS) {
        let key_clean: String = k.chars().filter(|c| !c.is_control()).take(64).collect();
        if key_clean.is_empty() {
            continue;
        }
        let k_low = key_clean.to_ascii_lowercase();
        let val_raw = match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => continue,
        };
        let v_clean: String = val_raw.chars().filter(|c| !c.is_control()).collect();
        let v_low = v_clean.to_ascii_lowercase();
        let is_sensitive_key = SENSITIVE_KEY_MARKERS.iter().any(|m| k_low.contains(m));
        let is_sensitive_val = v_low.contains("sig=")
            || v_low.contains("bearer ")
            || v_low.contains("ghp_")
            || v_low.contains("gho_")
            || v_low.contains("sk-")
            || v_low.contains("-----begin ")
            || v_low.contains("accountkey=");
        let safe_val = if is_sensitive_key || is_sensitive_val {
            "[REDACTED]".to_string()
        } else {
            v_clean.chars().take(MAX_VAL_CHARS).collect()
        };
        out.insert(key_clean, Value::String(safe_val));
    }
    Value::Object(out)
}

pub(crate) fn resource_type_clause(rtype: &str) -> String {
    match rtype.trim().to_ascii_lowercase().as_str() {
        "agent"
        | "ai-agent"
        | "workload-agent"
        | "llm-agent"
        | "self-hosted-llm"
        | "self-hosted-llm-endpoint" => {
            "(object_type = 'WorkloadAgent' \
             OR COALESCE(properties->>'type', '') ILIKE '%ai-agent%' \
             OR COALESCE(properties->>'type', '') ILIKE '%workload-agent%' \
             OR COALESCE(properties->>'type', '') ILIKE '%llm-agent%' \
             OR COALESCE(properties->>'type', '') ILIKE '%self-hosted-llm%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%microsoft.app/agents%' \
             OR properties ? 'agent_profile' \
             OR properties->'properties' ? 'agent_profile' \
             OR properties ? 'self_hosted_llm_profile' \
             OR properties->'properties' ? 'self_hosted_llm_profile')"
                .to_string()
        }
        "vm" | "compute" | "virtual-machine" | "virtualmachine" | "vmss" => {
            "((COALESCE(properties->>'type', '') ILIKE '%virtual-machine%' \
             OR COALESCE(properties->>'type', '') ILIKE '%virtualmachine%' \
             OR COALESCE(properties->>'type', '') ILIKE '%compute.vm%' \
             OR COALESCE(properties->>'type', '') ILIKE '%vm-scale-set%' \
             OR COALESCE(properties->>'type', '') ILIKE '%vmss%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%virtualmachines%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%virtualmachinescalesets%') \
             AND COALESCE(properties->'properties'->>'providerType', '') NOT ILIKE '%/extensions%' \
             AND COALESCE(properties->>'type', '') NOT ILIKE '%vm-extension%')"
                .to_string()
        }
        "aks" | "kubernetes" | "k8s" => {
            "(COALESCE(properties->>'type', '') ILIKE '%aks%' \
             OR COALESCE(properties->>'type', '') ILIKE '%kubernetes%' \
             OR COALESCE(properties->>'type', '') ILIKE '%container%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%containerservice%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%containerregistry%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%microsoft.app/%')"
                .to_string()
        }
        "db" => {
            "(COALESCE(properties->>'type', '') ILIKE '%postgres%' \
             OR COALESCE(properties->>'type', '') ILIKE '%redis%' \
             OR COALESCE(properties->>'type', '') ILIKE '%sql%' \
             OR COALESCE(properties->>'type', '') ILIKE '%database%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%dbforpostgresql%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%cache%')"
                .to_string()
        }
        "network" => {
            "(COALESCE(properties->>'type', '') ILIKE '%network%' \
             OR COALESCE(properties->>'type', '') ILIKE '%nsg%' \
             OR COALESCE(properties->>'type', '') ILIKE '%vnet%' \
             OR COALESCE(properties->>'type', '') ILIKE '%subnet%' \
             OR COALESCE(properties->>'type', '') ILIKE '%dns%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%network%')"
                .to_string()
        }
        "security" => {
            "(COALESCE(properties->>'type', '') ILIKE '%identity%' \
             OR COALESCE(properties->>'type', '') ILIKE '%authorization%' \
             OR COALESCE(properties->>'type', '') ILIKE '%vault%' \
             OR COALESCE(properties->>'type', '') ILIKE '%security%' \
             OR object_type IN ('PolicyArtifact', 'FrameworkControl'))"
                .to_string()
        }
        "storage" => {
            "(COALESCE(properties->>'type', '') ILIKE '%storage%' \
             OR COALESCE(properties->>'type', '') ILIKE '%disk%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%storage%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%compute/disks%')"
                .to_string()
        }
        "telemetry" | "monitor" => {
            "(COALESCE(properties->>'type', '') ILIKE '%monitor%' \
             OR COALESCE(properties->>'type', '') ILIKE '%insight%' \
             OR COALESCE(properties->>'type', '') ILIKE '%loganalytics%' \
             OR COALESCE(properties->>'type', '') ILIKE '%costmanagement%' \
             OR COALESCE(properties->>'type', '') ILIKE '%diagnostic%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%insights%' \
             OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%operationalinsights%')"
                .to_string()
        }
        _ => {
            let q_exact = pg_quote_literal(rtype.trim());
            let q_like = quote_like_contains(rtype.trim());
            format!(
                "(object_type = {q_exact} \
                 OR COALESCE(properties->>'type', '') = {q_exact} \
                 OR COALESCE(properties->>'type', '') ILIKE {q_like} ESCAPE '\\' \
                 OR COALESCE(properties->'properties'->>'providerType', '') ILIKE {q_like} ESCAPE '\\')"
            )
        }
    }
}

fn resource_tag_clause(raw_tag: &str) -> String {
    let trimmed = raw_tag.trim();
    if trimmed.is_empty() || trimmed == "=" {
        return String::from("(1 = 0)");
    }
    if let Some((k, v)) = trimmed.split_once('=') {
        let k = k.trim();
        let v = v.trim();
        if k.is_empty() || v.is_empty() {
            return String::from("(1 = 0)");
        }
        let qk = pg_quote_literal(k);
        let pv = quote_like_contains(v);
        let pk = quote_like_contains(k);
        return format!(
            "(COALESCE(properties->'properties'->'tags'->>{qk}, '') ILIKE {pv} ESCAPE '\\' \
             OR COALESCE(properties->'tags'->>{qk}, '') ILIKE {pv} ESCAPE '\\' \
             OR (COALESCE((properties->'properties'->'tags')::text, '') ILIKE {pk} ESCAPE '\\' \
                 AND COALESCE((properties->'properties'->'tags')::text, '') ILIKE {pv} ESCAPE '\\') \
             OR (COALESCE((properties->'tags')::text, '') ILIKE {pk} ESCAPE '\\' \
                 AND COALESCE((properties->'tags')::text, '') ILIKE {pv} ESCAPE '\\'))"
        );
    }
    let pat = quote_like_contains(trimmed);
    format!(
        "(COALESCE((properties->'properties'->'tags')::text, '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE((properties->'tags')::text, '') ILIKE {pat} ESCAPE '\\')"
    )
}

fn resource_env_clause(raw_env: &str) -> String {
    let low = raw_env.trim().to_ascii_lowercase();
    match low.as_str() {
        "benchmark" | "bench" | "lab" | "labs" | "sandbox" | "gym" => {
            let mut terms: Vec<String> = Vec::new();
            for kw in ["sregym", "cybergym", "benchmark", "sandbox", "lab"] {
                let pat = quote_like_contains(kw);
                terms.push(format!(
                    "id ILIKE {pat} ESCAPE '\\' \
                     OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\' \
                     OR COALESCE(properties->'properties'->>'resourceGroup', '') ILIKE {pat} ESCAPE '\\' \
                     OR COALESCE((properties->'properties'->'tags')::text, '') ILIKE {pat} ESCAPE '\\' \
                     OR COALESCE((properties->'tags')::text, '') ILIKE {pat} ESCAPE '\\'"
                ));
            }
            format!("({})", terms.join(" OR "))
        }
        "prod" | "production" => {
            let mut excl: Vec<String> = Vec::new();
            for kw in ["sregym", "cybergym", "benchmark", "sandbox"] {
                let pat = quote_like_contains(kw);
                excl.push(format!(
                    "id NOT ILIKE {pat} ESCAPE '\\' \
                     AND COALESCE(properties->>'name', '') NOT ILIKE {pat} ESCAPE '\\' \
                     AND COALESCE(properties->'properties'->>'resourceGroup', '') NOT ILIKE {pat} ESCAPE '\\' \
                     AND COALESCE((properties->'properties'->'tags')::text, '') NOT ILIKE {pat} ESCAPE '\\' \
                     AND COALESCE((properties->'tags')::text, '') NOT ILIKE {pat} ESCAPE '\\'"
                ));
            }
            format!("({})", excl.join(" AND "))
        }
        _ => {
            let pat = quote_like_contains(raw_env.trim());
            format!(
                "(COALESCE((properties->'properties'->'tags')::text, '') ILIKE {pat} ESCAPE '\\' \
                 OR COALESCE((properties->'tags')::text, '') ILIKE {pat} ESCAPE '\\' \
                 OR COALESCE(properties->'properties'->>'resourceGroup', '') ILIKE {pat} ESCAPE '\\' \
                 OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\')"
            )
        }
    }
}

pub(crate) fn resource_freetext_clause(q: &str) -> String {
    let pat = quote_like_contains(q);
    format!(
        "(id ILIKE {pat} ESCAPE '\\' \
         OR object_type ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->>'title', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->>'type', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->>'location', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->>'location', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->>'resourceGroup', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE((properties->'properties'->'tags')::text, '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE((properties->'tags')::text, '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->>'ipAddress', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->'properties'->>'ipAddress', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->'properties'->>'privateIPAddress', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->'properties'->'hardwareProfile'->>'vmSize', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->'properties'->'osProfile'->>'computerName', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->'properties'->'dnsSettings'->>'fqdn', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->'properties'->>'namespace', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE(properties->>'namespace', '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE((properties->'agent_profile')::text, '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE((properties->'properties'->'agent_profile')::text, '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE((properties->'self_hosted_llm_profile')::text, '') ILIKE {pat} ESCAPE '\\' \
         OR COALESCE((properties->'properties'->'self_hosted_llm_profile')::text, '') ILIKE {pat} ESCAPE '\\')"
    )
}

pub(crate) fn subscription_scope_hash(raw: &str) -> String {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.starts_with("scope-") && norm.len() > 6 {
        return norm;
    }
    let hex = crate::domains::agent_gateway::sha256_hex(&norm);
    format!("scope-{}", hex.get(..16).unwrap_or(&hex))
}

/// True for the grouping key of resources whose Azure id names no subscription, such as
/// tenant-level role definitions. The inventory observer files them under the scope hash of
/// `"unknown"`, which is not a subscription and MUST NOT be listed or counted as one.
pub(crate) fn is_unattributed_subscription_key(key: &str) -> bool {
    subscription_scope_hash(key) == subscription_scope_hash("unknown")
}

pub(crate) fn parse_structured_search_token(raw_tok: &str) -> Option<String> {
    let (prefix, val) = raw_tok.split_once(':')?;
    let val = val.trim();
    if val.is_empty() {
        return None;
    }
    match prefix.trim().to_ascii_lowercase().as_str() {
        "type" | "kind" => Some(resource_type_clause(val)),
        "rg" | "resourcegroup" => {
            let pat = quote_like_contains(val);
            Some(format!(
                "(COALESCE(properties->'properties'->>'resourceGroup', '') ILIKE {pat} ESCAPE '\\' \
                 OR COALESCE(properties->>'resource_group', '') ILIKE {pat} ESCAPE '\\' \
                 OR id ILIKE {pat} ESCAPE '\\')"
            ))
        }
        "sub" | "subscription" => {
            let pat = quote_like_contains(val);
            let scope_hash = subscription_scope_hash(val);
            let scope_exact = pg_quote_literal(&scope_hash);
            let scope_pat = quote_like_contains(&scope_hash);
            Some(format!(
                "(COALESCE(properties->>'subscription_id', '') ILIKE {pat} ESCAPE '\\' \
                 OR COALESCE(properties->'properties'->>'subscriptionId', '') ILIKE {pat} ESCAPE '\\' \
                 OR id = {scope_exact} \
                 OR id ILIKE {scope_pat} ESCAPE '\\' \
                 OR id ILIKE {pat} ESCAPE '\\')"
            ))
        }
        "loc" | "location" | "region" => {
            let pat = quote_like_contains(val);
            Some(format!(
                "(COALESCE(properties->>'location', '') ILIKE {pat} ESCAPE '\\' \
                 OR COALESCE(properties->'properties'->>'location', '') ILIKE {pat} ESCAPE '\\')"
            ))
        }
        "tag" | "tags" | "label" => Some(resource_tag_clause(val)),
        "env" | "workload" => Some(resource_env_clause(val)),
        "ns" | "namespace" => {
            let pat = quote_like_contains(val);
            Some(format!(
                "(COALESCE(properties->'properties'->>'namespace', '') ILIKE {pat} ESCAPE '\\' \
                 OR COALESCE(properties->>'namespace', '') ILIKE {pat} ESCAPE '\\' \
                 OR COALESCE((properties->'properties'->'tags')::text, '') ILIKE {pat} ESCAPE '\\' \
                 OR id ILIKE {pat} ESCAPE '\\')"
            ))
        }
        _ => None,
    }
}

pub(super) fn classify_rule_vertical(rule_ref: &str) -> &'static str {
    let low = rule_ref.to_ascii_lowercase();
    if low.contains("cost")
        || low.contains("finops")
        || low.contains("budget")
        || low.contains("idle")
        || low.contains("cost-center")
    {
        "cost-governance"
    } else if low.contains("identity")
        || low.contains("role")
        || low.contains("authorization")
        || low.contains("tag")
        || low.contains("owner")
        || low.contains("environment")
        || low.contains("policy")
        || low.contains("key-vault")
        || low.contains("secret")
    {
        "change-safety"
    } else if low.contains("network")
        || low.contains("nsg")
        || low.contains("compute")
        || low.contains("aks")
        || low.contains("vm")
        || low.contains("host")
        || low.contains("availability")
        || low.contains("postgres")
        || low.contains("redis")
        || low.contains("storage")
        || low.contains("disk")
    {
        "resilience"
    } else {
        "unattributed"
    }
}

pub(super) fn classify_rule_domain_with_meta(
    rule_ref: &str,
    category: &str,
    resource_type: &str,
) -> &'static str {
    let cat = category.trim().to_ascii_lowercase();
    if cat.contains("cost") || cat.contains("finops") || cat.contains("budget") {
        return "cost";
    }
    if cat.contains("sec") || cat.contains("vuln") || cat.contains("identity") {
        return "sec";
    }
    if cat.contains("config")
        || cat.contains("governance")
        || cat.contains("compliance")
        || cat.contains("tag")
        || cat.contains("change")
    {
        return "cfg";
    }
    if cat.contains("rel")
        || cat.contains("sre")
        || cat.contains("avail")
        || cat.contains("resil")
        || cat.contains("perf")
        || cat.contains("ops")
    {
        return "sre";
    }
    let combined = format!("{rule_ref} {resource_type}");
    classify_rule_domain(&combined)
}

pub(super) fn classify_rule_domain(rule_ref: &str) -> &'static str {
    let low = rule_ref.to_ascii_lowercase();
    if low.contains("cost")
        || low.contains("finops")
        || low.contains("budget")
        || low.contains("llm")
    {
        "cost"
    } else if low.contains("nsg")
        || low.contains("rdp")
        || low.contains("ssh")
        || low.contains("role-assignment")
        || low.contains("wildcard")
        || low.contains("privileged")
        || low.contains("key-vault")
        || low.contains("secret")
        || low.contains("ddos")
        || low.contains("security")
        || low.contains("cve")
        || low.contains("ssl")
        || low.contains("tls")
        || low.contains("rbac")
    {
        "sec"
    } else if low.contains("tag")
        || low.contains("owner")
        || low.contains("environment")
        || low.contains("network.interface")
        || low.contains("resource-group")
        || low.contains("config")
        || low.contains("baseline")
        || low.contains("change")
    {
        "cfg"
    } else {
        "sre"
    }
}

pub async fn fetch_summary(db: &DbHandle) -> Value {
    let (audit, resources, incidents, baseline_cov, subs_res) = tokio::join!(
        db.query_single_readonly(
            "SELECT count(*), \
             count(*) FILTER (WHERE mode = 'shadow'), \
             count(*) FILTER (WHERE mode = 'enforce'), \
             count(*) FILTER (WHERE action_kind = 'hil.requested'), \
             count(*) FILTER (WHERE action_kind = 'hil.timeout'), \
             max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
             FROM audit_log"
        ),
        db.query_single_readonly(
            "SELECT count(*), \
             count(*) FILTER (WHERE object_type = 'Resource'), \
             count(*) FILTER (WHERE object_type = 'Rule'), \
             COALESCE(max(revision), 0) \
             FROM ontology_resource"
        ),
        db.query_single_readonly(
            "SELECT count(*), \
             count(*) FILTER (WHERE projected_state NOT IN ('resolved', 'closed')) \
             FROM operator_incident_projection"
        ),
        db.query_single_readonly(
            "SELECT violated, compliant, abstained FROM ( \
               SELECT COALESCE((value->>'violated_count')::bigint, 0) AS violated, \
                      COALESCE((value->>'compliant_count')::bigint, 0) AS compliant, \
                      COALESCE((value->>'abstained_count')::bigint, 0) AS abstained, \
                      0 AS prio, updated_at AS ts \
               FROM state_kv WHERE key = 'baseline-evaluation:latest' OR key LIKE 'baseline-evaluation:coverage:%' \
               UNION ALL \
               SELECT count(*) FILTER (WHERE state = 'open') AS violated, \
                      count(*) FILTER (WHERE state = 'resolved') AS compliant, \
                      0::bigint AS abstained, \
                      1 AS prio, COALESCE(max(detected_at), NOW()) AS ts \
               FROM ontology_finding \
               HAVING count(*) > 0 \
             ) sub ORDER BY prio ASC, ts DESC LIMIT 1"
        ),
        db.query_single_readonly(
            "SELECT COALESCE(NULLIF(properties->>'subscription_id',''), NULLIF(properties->'properties'->>'subscriptionId',''), CASE WHEN id LIKE 'scope-%' THEN split_part(id, '/', 1) WHEN id LIKE '/subscriptions/%' THEN split_part(id, '/', 3) ELSE '' END) AS sub_key, \
             count(*), \
             COALESCE(NULLIF(MAX(CASE WHEN LOWER(COALESCE(properties->>'type','')) = 'subscription' THEN COALESCE(properties->>'name','') END), ''), '') \
             FROM ontology_resource WHERE object_type = 'Resource' \
             GROUP BY 1 ORDER BY 2 DESC LIMIT 20"
        ),
    );

    let (Ok(a), Ok(r), Ok(i)) = (audit, resources, incidents) else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/summary",
            "postgres_unreachable",
        );
    };

    let ar = a.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let rr = r.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let ir = i.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let br = baseline_cov
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .unwrap_or_default();
    let subscriptions: Vec<Value> = subs_res
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .filter_map(|row| {
                    let raw = cell_str(row, 0);
                    let trimmed = raw.trim();
                    if trimmed.is_empty() || is_unattributed_subscription_key(trimmed) {
                        return None;
                    }
                    let cnt = cell_i64(row, 1).unwrap_or(0);
                    let display_name = cell_str(row, 2);
                    let prefix: String = trimmed.chars().take(8).collect();
                    let masked = if !display_name.is_empty() && display_name != trimmed {
                        display_name.clone()
                    } else if trimmed.len() > 10 {
                        format!("sub-{prefix}…")
                    } else {
                        trimmed.to_string()
                    };
                    Some(json!({
                        "id": trimmed,
                        "name": if display_name.is_empty() { Value::Null } else { json!(display_name) },
                        "scope_id": subscription_scope_hash(trimmed),
                        "label": format!("{masked} ({cnt}개 리소스)"),
                        "resource_count": cnt
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    let audit_total = cell_i64(ar, 0).unwrap_or(0);
    let audit_shadow = cell_i64(ar, 1).unwrap_or(0);
    let audit_enforce = cell_i64(ar, 2).unwrap_or(0);
    let hil_requested = cell_i64(ar, 3).unwrap_or(0);
    let hil_timeout = cell_i64(ar, 4).unwrap_or(0);
    let hil_pending = (hil_requested - hil_timeout).max(0);
    let latest_audit_at = cell_str(ar, 5);

    let observed_resources = cell_i64(rr, 0).unwrap_or(0);
    let azure_resources = cell_i64(rr, 1).unwrap_or(0);
    let active_rules = cell_i64(rr, 2).unwrap_or(0);
    let max_revision = cell_i64(rr, 3).unwrap_or(0);

    let incidents_total = cell_i64(ir, 0).unwrap_or(0);
    let open_incidents = cell_i64(ir, 1).unwrap_or(0);
    let baseline_violated = cell_i64(&br, 0);
    let baseline_compliant = cell_i64(&br, 1);
    let baseline_abstained = cell_i64(&br, 2);

    let data = json!({
        "observed_resources": observed_resources,
        "azure_resources": azure_resources,
        "active_rules": active_rules,
        "ontology_max_revision": max_revision,
        "active_risks": open_incidents,
        "open_incidents": open_incidents,
        "incident_projections_total": incidents_total,
        "baseline_violated": baseline_violated,
        "baseline_compliant": baseline_compliant,
        "baseline_abstained": baseline_abstained,
        "human_review_pending": hil_pending,
        "hil_requested_total": hil_requested,
        "hil_timeout_total": hil_timeout,
        "audit_events": audit_total,
        "audit_shadow": audit_shadow,
        "audit_enforce": audit_enforce,
        "shadow_share": ratio_opt(audit_shadow, audit_total),
        "enforce_share": ratio_opt(audit_enforce, audit_total),
        "subscriptions": subscriptions,
        "last_recorded_at": if latest_audit_at.is_empty() { Value::Null } else { json!(latest_audit_at) },
        "data_sources": {
            "source": "postgres-direct",
            "tables": [
                "audit_log",
                "ontology_resource",
                "operator_incident_projection",
                "state_kv"
            ]
        }
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "audit_total": audit_total,
        "audit_shadow": audit_shadow,
        "audit_enforce": audit_enforce,
        "latest_audit_at": latest_audit_at,
        "ontology_resources_total": observed_resources,
        "ontology_max_revision": max_revision,
        "incident_projections_total": incidents_total,
        "data": data
    })
}
