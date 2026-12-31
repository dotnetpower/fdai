// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reader-facing names of the groups in a chart: `(Korean, English)`.

use super::*;

/// Falls back to the raw type, which is still true, when no name is known.
pub(super) fn resource_type_names(raw: &str) -> (String, String) {
    let known = match raw.trim().to_ascii_lowercase().as_str() {
        "authorization.role-assignment" => ("역할 할당", "Role assignments"),
        "authorization.role-definition" => ("역할 정의", "Role definitions"),
        "resource-group" => ("리소스 그룹", "Resource groups"),
        "subscription" => ("구독", "Subscriptions"),
        "managed-identity" => ("관리 ID", "Managed identities"),
        "network.interface" => ("네트워크 인터페이스", "Network interfaces"),
        "network.subnet" => ("서브넷", "Subnets"),
        "network.vnet" => ("가상 네트워크", "Virtual networks"),
        "network.nsg" => ("네트워크 보안 그룹", "Network security groups"),
        "network.public-ip" => ("공용 IP", "Public IPs"),
        "network.load-balancer" => ("부하 분산 장치", "Load balancers"),
        "network.nat-gateway" => ("NAT 게이트웨이", "NAT gateways"),
        "network.route-table" => ("경로 테이블", "Route tables"),
        "network.firewall" => ("방화벽", "Firewalls"),
        "network.private-endpoint" => ("프라이빗 엔드포인트", "Private endpoints"),
        "network.private-dns-zone" => ("프라이빗 DNS 영역", "Private DNS zones"),
        "network.private-dns-zone-link" => ("프라이빗 DNS 연결", "Private DNS zone links"),
        "network.private-dns-zone-group" => ("프라이빗 DNS 영역 그룹", "Private DNS zone groups"),
        "network.dns-zone" => ("DNS 영역", "DNS zones"),
        "network.virtual-network-gateway" => ("가상 네트워크 게이트웨이", "Virtual network gateways"),
        "network.registered-domain" => ("등록 도메인", "Registered domains"),
        "network.cdn-profile" => ("CDN 프로필", "CDN profiles"),
        "observability.network-monitor" => ("네트워크 감시자", "Network watchers"),
        "compute.container-app" => ("컨테이너 앱", "Container apps"),
        "compute.container-app-environment" => ("컨테이너 앱 환경", "Container app environments"),
        "compute.container-app-job" => ("컨테이너 앱 작업", "Container app jobs"),
        "compute.vm" => ("가상 머신", "Virtual machines"),
        "compute.vm-scale-set" => ("가상 머신 확장 집합", "VM scale sets"),
        "compute.vm-run-command" => ("VM 실행 명령", "VM run commands"),
        "compute.vm-shutdown-schedule" => ("VM 자동 종료 일정", "VM shutdown schedules"),
        "compute.function" => ("함수 앱", "Function apps"),
        "app-service-plan" => ("앱 서비스 플랜", "App Service plans"),
        "disk" => ("디스크", "Disks"),
        "object-storage" => ("스토리지 계정", "Storage accounts"),
        "container-registry" => ("컨테이너 레지스트리", "Container registries"),
        "log-workspace" => ("로그 작업 영역", "Log workspaces"),
        "application-insights" => ("애플리케이션 인사이트", "Application Insights"),
        "action-group" => ("알림 작업 그룹", "Action groups"),
        "secret-store" => ("키 자격 증명 모음", "Key vaults"),
        "postgresql-server" => ("PostgreSQL 서버", "PostgreSQL servers"),
        "mysql-server" => ("MySQL 서버", "MySQL servers"),
        "kubernetes-cluster" => ("AKS 클러스터", "AKS clusters"),
        "kubernetes-node-pool" => ("AKS 노드 풀", "AKS node pools"),
        "llm-endpoint" => ("AI 모델 엔드포인트", "AI model endpoints"),
        "llm-model-deployment" => ("AI 모델 배포", "AI model deployments"),
        "ai-project" => ("AI 프로젝트", "AI projects"),
        "managed-certificate" => ("관리형 인증서", "Managed certificates"),
        "workflow.logic-app" => ("논리 앱", "Logic apps"),
        "workflow.api-connection" => ("API 연결", "API connections"),
        "event-grid-topic" => ("Event Grid 토픽", "Event Grid topics"),
        "backup-vault" => ("백업 자격 증명 모음", "Backup vaults"),
        _ => return (raw.trim().to_string(), raw.trim().to_string()),
    };
    (known.0.to_string(), known.1.to_string())
}

/// Azure Resource Manager types with their types in the inventory.
pub(crate) const ARM_TYPES: [(&str, &str); 28] = [
    ("microsoft.app/containerapps", "compute.container-app"),
    ("microsoft.app/managedenvironments", "compute.container-app-environment"),
    ("microsoft.app/jobs", "compute.container-app-job"),
    ("microsoft.authorization/roleassignments", "authorization.role-assignment"),
    ("microsoft.compute/disks", "disk"),
    ("microsoft.compute/virtualmachines", "compute.vm"),
    ("microsoft.compute/virtualmachinescalesets", "compute.vm-scale-set"),
    ("microsoft.containerregistry/registries", "container-registry"),
    ("microsoft.containerservice/managedclusters", "kubernetes-cluster"),
    ("microsoft.dbforpostgresql/flexibleservers", "postgresql-server"),
    ("microsoft.insights/components", "application-insights"),
    ("microsoft.insights/actiongroups", "action-group"),
    ("microsoft.keyvault/vaults", "secret-store"),
    ("microsoft.logic/workflows", "workflow.logic-app"),
    ("microsoft.managedidentity/userassignedidentities", "managed-identity"),
    ("microsoft.network/loadbalancers", "network.load-balancer"),
    ("microsoft.network/networkinterfaces", "network.interface"),
    ("microsoft.network/networksecuritygroups", "network.nsg"),
    ("microsoft.network/privatednszones", "network.private-dns-zone"),
    ("microsoft.network/privateendpoints", "network.private-endpoint"),
    ("microsoft.network/publicipaddresses", "network.public-ip"),
    ("microsoft.network/routetables", "network.route-table"),
    ("microsoft.network/virtualnetworks", "network.vnet"),
    ("microsoft.operationalinsights/workspaces", "log-workspace"),
    ("microsoft.storage/storageaccounts", "object-storage"),
    ("microsoft.web/connections", "workflow.api-connection"),
    ("microsoft.web/serverfarms", "app-service-plan"),
    ("microsoft.web/sites", "compute.function"),
];

/// The change ledger names a resource by its Azure Resource Manager type.
pub(super) fn arm_type_names(raw: &str) -> (String, String) {
    let arm = raw.trim().to_ascii_lowercase();
    let known = ARM_TYPES.iter().find(|(known, _)| *known == arm).map_or(arm.as_str(), |(_, kind)| kind);
    resource_type_names(known)
}

pub(super) fn severity_names(raw: &str) -> (String, String) {
    let known = match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => ("치명적", "Critical"),
        "high" => ("높음", "High"),
        "medium" => ("보통", "Medium"),
        "low" => ("낮음", "Low"),
        "info" | "informational" => ("정보", "Informational"),
        "" => ("심각도 없음", "No severity"),
        _ => return (raw.trim().to_string(), raw.trim().to_string()),
    };
    (known.0.to_string(), known.1.to_string())
}

pub(super) fn severity_tone(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" | "high" => "bad",
        "medium" => "warn",
        _ => "neutral",
    }
}

/// `(Korean, English, tone)`. A state that only says that provisioning finished is named as such,
/// because it does not say whether the resource runs.
pub(super) fn resource_state_names(raw: &str) -> (String, String, &'static str) {
    let low = raw.trim().to_ascii_lowercase();
    let state = low.strip_prefix("powerstate/").unwrap_or(&low);
    let (ko, en, tone) = match state {
        "" => ("상태 미측정", "State not measured", "neutral"),
        "running" | "started" => ("실행 중", "Running", "ok"),
        "ready" | "active" | "online" | "available" => ("준비됨", "Ready", "ok"),
        "enabled" => ("사용", "Enabled", "ok"),
        "disabled" => ("사용 안 함", "Disabled", "warn"),
        "stopped" => ("중지", "Stopped", "warn"),
        "deallocated" => ("중지(할당 해제)", "Stopped (deallocated)", "warn"),
        "succeeded" => ("배포 완료(실행 상태 미측정)", "Provisioned (run state not measured)", "neutral"),
        "failed" => ("실패", "Failed", "bad"),
        "creating" => ("생성 중", "Creating", "neutral"),
        "updating" => ("업데이트 중", "Updating", "neutral"),
        "deleting" => ("삭제 중", "Deleting", "neutral"),
        "unknown" => ("알 수 없음", "Unknown", "neutral"),
        _ => {
            let shown = raw.trim().trim_start_matches("PowerState/").to_string();
            return (shown.clone(), shown, "neutral");
        }
    };
    (ko.to_string(), en.to_string(), tone)
}

pub(super) fn approval_status_names(raw: &str) -> (String, String, &'static str) {
    let (ko, en, tone) = match raw.trim().to_ascii_lowercase().as_str() {
        "waiting" => ("승인 대기", "Waiting", "warn"),
        "approved" | "approve" => ("승인됨", "Approved", "ok"),
        "rejected" | "reject" | "denied" => ("거절됨", "Rejected", "bad"),
        "approved_ready_to_execute" => ("승인됨(실행 대기)", "Approved, ready to run", "ok"),
        "resolved" => ("처리됨", "Resolved", "neutral"),
        "expired" => ("시간 초과(결정 없음)", "Expired (no decision)", "neutral"),
        "executed" | "completed" | "done" => ("실행 완료", "Executed", "ok"),
        "cancelled" | "canceled" | "withdrawn" => ("취소됨", "Cancelled", "neutral"),
        "superseded" => ("새 요청으로 대체됨", "Superseded", "neutral"),
        _ => return (raw.trim().to_string(), raw.trim().to_string(), "neutral"),
    };
    (ko.to_string(), en.to_string(), tone)
}

pub(super) fn incident_state_names(raw: &str) -> (String, String) {
    let known = match raw.trim().to_ascii_lowercase().as_str() {
        "open" => ("열림", "Open"),
        "acknowledged" => ("확인됨", "Acknowledged"),
        "triaging" => ("분류 중", "Triaging"),
        "in_progress" => ("처리 중", "In progress"),
        "mitigated" => ("완화됨", "Mitigated"),
        _ => return (raw.trim().to_string(), raw.trim().to_string()),
    };
    (known.0.to_string(), known.1.to_string())
}

/// The control catalog names the `fdai.mon.*` checks. The other kinds have the names of the alert
/// screen (`OPS_ALERT_KIND_TEXT`).
pub(crate) fn alert_category_names(raw: &str) -> (String, String) {
    let known = match raw {
        "two_layer_rca" => ("원인 상관 분석", "Root cause correlation"),
        "service_health_outage" => ("Azure 서비스 장애", "Azure service outage"),
        "service_health_advisory" => ("Azure 서비스 공지", "Azure service advisory"),
        "nsg_risky_port" => ("위험 포트 인터넷 개방", "Risky port open to the internet"),
        "unauthorized_change" => ("승인 기록 없는 변경", "Change without an approval record"),
        "shield_attack_path" => ("공격 경로", "Attack path"),
        "resource_state_degraded" => ("리소스 상태 저하", "Resource state degraded"),
        "resource_health_unavailable" => ("리소스 사용 불가", "Resource unavailable"),
        "metric_stress_critical" => ("지표 임계 초과", "Metric over threshold"),
        "log_volume_growth" => ("로그 양 급증", "Log volume growth"),
        "log_error_burst" => ("로그 오류 급증", "Log error burst"),
        "fdai_installation_acts" => ("FDAI 설치가 만든 리소스와 연결", "Resources set up by the FDAI installation"),
        "fdai_installation_changes" => ("FDAI 설치가 만들거나 바꾼 리소스", "Resources made or changed by the FDAI installation"),
        "fdai_installation_update" => ("FDAI 업데이트로 바뀐 리소스", "Resources changed by an FDAI update"),
        "fdai_installation_downgrade" => ("FDAI를 예전 버전으로 되돌림", "FDAI returned to an older version"),
        "fdai_other_installation" => ("이 구독에 설치되는 다른 FDAI", "Another FDAI installed in this subscription"),
        "fdai_missed_alerts" => ("이전 버전이 알리지 못한 작업", "Acts that an earlier version did not report"),
        "fdai_installation_roles" => ("FDAI 설치가 부여한 권한", "Roles given by the FDAI installation"),
        "activity_threat_hit" => ("의심 활동 로그", "Suspicious activity"),
        "k8s_workload_anomaly" => ("AKS 워크로드 이상", "AKS workload anomaly"),
        "hot_calibration_drift" => ("판정 보정 이탈", "Calibration change"),
        "forseti_opa_violation" => ("정책 위반", "Policy violation"),
        "cost_anomaly_spike" => ("비용 급증", "Cost spike"),
        "backup_job_failure" => ("백업 작업 실패", "Backup job failure"),
        "capacity_running_out" => ("할당량·주소·연결 포트 부족", "Quota, addresses or ports run out"),
        "credential_expiring" => ("인증서·비밀·키 만료", "Certificate, secret or key ends"),
        "backup_vault_failed" => ("백업 저장소 오류", "Backup vault problem"),
        "resource_health_degraded" => ("리소스 성능 저하", "Resource degraded"),
        "resource_health_outage" => ("Azure 리소스 장애", "Azure resource outage"),
        "defender_security_alert" => ("Defender 보안 경고", "Defender security alert"),
        "cloud_security_posture_drift" => ("보안 설정 이탈", "Weaker security posture"),
        "agent_issue" => ("에이전트 문제", "Agent issue"),
        "agent_verdict" => ("에이전트 판정", "Agent verdict"),
        "uncategorized" => ("종류 없음", "No category"),
        "fdai.mon.activity_log_coverage_gap" => ("활동 로그 수집 범위 누락", "Activity log coverage gap"),
        _ => return control_names(raw).unwrap_or_else(|| (raw.to_string(), raw.to_string())),
    };
    (known.0.to_string(), known.1.to_string())
}

fn control_names(id: &str) -> Option<(String, String)> {
    static NAMES: std::sync::LazyLock<Vec<(String, String, String)>> = std::sync::LazyLock::new(|| {
        let catalog: Value = serde_json::from_str(include_str!(
            "../../../../rule-catalog/subscription-security/mandatory-controls.json"
        ))
        .unwrap_or(Value::Null);
        let mut names = Vec::new();
        collect_control_names(&catalog, &mut names);
        names
    });
    NAMES.iter().find(|(control, _, _)| control == id).map(|(_, ko, en)| (ko.clone(), en.clone()))
}

fn collect_control_names(node: &Value, names: &mut Vec<(String, String, String)>) {
    let text = |field: &str| node.get(field).and_then(Value::as_str);
    if let (Some(id), Some(ko), Some(en)) = (text("id"), text("title_ko"), text("title_en")) {
        names.push((id.to_string(), ko.to_string(), en.to_string()));
        return;
    }
    match node {
        Value::Array(items) => items.iter().for_each(|v| collect_control_names(v, names)),
        Value::Object(fields) => fields.values().for_each(|v| collect_control_names(v, names)),
        _ => {}
    }
}

/// Azure region display names. The inventory holds the short name.
pub(super) fn location_names(raw: &str) -> (String, String) {
    if raw.trim().is_empty() {
        return ("위치 없음(역할 할당 등)".into(), "No location (role assignments etc.)".into());
    }
    let ko = super::human_location_ko(raw);
    (ko, raw.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provisioning_success_is_not_shown_as_running() {
        assert_eq!(resource_state_names("Succeeded").2, "neutral");
        assert!(resource_state_names("Succeeded").0.contains("실행 상태 미측정"));
        assert_eq!(resource_state_names("PowerState/deallocated").0, "중지(할당 해제)");
        assert_eq!(resource_state_names("").0, "상태 미측정");
    }

    #[test]
    fn a_mandatory_check_has_its_catalog_name() {
        assert_eq!(alert_category_names("fdai.mon.al-14").0, "진단 설정 삭제");
        assert_eq!(alert_category_names("vendor_kind").1, "vendor_kind");
    }

    #[test]
    fn an_unknown_type_keeps_its_raw_name() {
        assert_eq!(resource_type_names("vendor.widget").0, "vendor.widget");
        assert_eq!(resource_type_names("network.nsg").1, "Network security groups");
    }
}
