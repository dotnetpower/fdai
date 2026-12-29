//! Mandatory monitoring definitions (`/api/v1/governance/mandatory-controls`).
//!
//! The catalog is compiled in like the sibling `subscription-security/rules.json`, so a dev
//! checkout and the packaged image serve the same definitions. These are not detection rules and
//! never enter the rule totals, paging, or the severity lock.

use super::*;
use serde::{Deserialize, Serialize};

const CATALOG_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/mandatory-controls.json");
const DETECTORS_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/extended-148-detectors.json");
const SHIELD_RULES_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/rules.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Tier {
    Core,
    Extended,
}

/// A related detection with its name and the detection rule that carries it.
#[derive(Clone, Debug, Serialize)]
pub(super) struct DetectionRef {
    pub id: String,
    pub rule_id: String,
    pub title_en: String,
    pub title_ko: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct MandatoryDefinition {
    pub id: String,
    /// Monitored area: `activity_log`, `periodic_query` or `extended`. Not the same as the tier.
    pub section: String,
    pub tier: Tier,
    pub title_en: String,
    pub title_ko: String,
    pub priority: String,
    pub azure_operations: Vec<String>,
    pub data_sources: Vec<String>,
    /// Filled from [`criteria_en`] when the catalog has no English text.
    #[serde(default)]
    pub criteria_en: String,
    /// Shown as the full sentence from [`criteria_ko`]; the catalog keeps its short notes.
    pub criteria_ko: String,
    pub rollout_mode: String,
    #[serde(default)]
    pub mitre_techniques: Vec<String>,
    #[serde(default)]
    pub existing_det_refs: Vec<String>,
    /// `existing_det_refs` with names, filled from the detector and rule catalogs.
    #[serde(skip_deserializing)]
    pub detections: Vec<DetectionRef>,
}

#[derive(Debug, Deserialize)]
struct CatalogFile {
    catalog_id: String,
    controls: Vec<MandatoryDefinition>,
}

/// English wording of the catalog's `criteria_ko`, by control.
fn criteria_en(id: &str) -> &'static str {
    match id.strip_prefix("fdai.mon.").unwrap_or(id) {
        "al-01" | "al-23" | "al-26" | "al-28" => "Any caller outside the deployment pipelines",
        "al-02" | "al-21" => "Any caller outside the allowlist",
        "al-03" => "Callers outside the allowlist, or repeated calls",
        "al-04" => "Callers outside the allowlist, a new IP address, or repeated calls within 10 minutes",
        "al-05" => "Starting a stopped app, or any start between 00:00 and 06:00",
        "al-06" => "Owner or Contributor granted, or a caller outside the allowlist (allowed in daytime only)",
        "al-07" | "al-11" | "al-12" | "al-13" | "al-16" => "Every occurrence",
        "al-08" => "A subscription or region that is not approved",
        "al-09" => "Every new app or slot, and slots named restore-*",
        "al-10" => "A rule that allows the internet, or a new public IP address",
        "al-14" => "Every deletion, and every change except a CI/CD change that keeps the alert or diagnostic setting on (possible attempt to avoid detection)",
        "al-15" => "A policy assignment is deleted or stops being enforced, an exemption is added, or anyone other than CI/CD changes an assignment",
        "al-17" => "A plan is switched to Free",
        "al-18" => "Changed to allow=true",
        "al-19" => "Callers outside the allowlist, a new IP address, or repeated calls",
        "al-20" => "A model or capacity that is not approved",
        "al-22" => "Links issued by a caller outside allowed_disk_export_callers",
        "al-24" => "Every deletion; a change only when it turns soft delete off",
        "al-25" => "Every deletion and purge; an access policy change by a caller outside the deployment pipelines",
        "al-27" => "Every occurrence, without exception",
        "al-29" => "Callers outside the allowlist and the deployment pipelines",
        "al-30" => "Every deletion, also of a firewall of another vendor on the way to the internet; a subnet that no longer passes its firewall; a change only when the WAF is set to detection mode or disabled, or threat intelligence is Off",
        "al-31" => "A high-cost VM size (high_cost_vm_size_prefixes) requested by a caller outside approved_high_cost_compute_callers",
        "al-32" => "Every deletion and purge; a change only when retention drops below min_log_retention_days (default 30 days)",
        "pq-01" => "A stopped app receives requests; or between 00:00 and 06:00 KST, traffic, CPU time or connections reach 3 times the two-week average for the same hours. Slots and staging included",
        "pq-02" => "restore-* or unapproved slots, Microsoft.Web/serverFarms delegation, Basic Auth turned on, NSG or SQL firewall open to the internet, new public IP addresses. Higher priority when the caller is not a deployment pipeline",
        "pq-03" => "Deployments from outside the pipelines (zip, Kudu, file write); a weekly list of apps with WEBSITE_RUN_FROM_PACKAGE other than 1 or SCM Basic Auth on; optional check of Kudu files, WebJobs, processes and traces",
        "ex-01" => "Sign-ins from many regions or IP addresses in a short time, success after failures, impossible travel",
        "ex-02" => "A sign-in that succeeded without MFA although Conditional Access should require it",
        "ex-03" => "Callers outside the allowlist, a new IP address, repeated calls within 10 minutes, or right after a role assignment",
        "ex-04" => "Destinations outside the allowlist, large transfers, or threats that a firewall found (logs of Azure Firewall and other vendors, VNet flow logs, DNS, NAT)",
        "ex-05" => "Every high-priority event is sent to Teams and SMS through an Action Group",
        "ex-06" => "Usage metric alerts and budget alerts, with an approval-gated containment runbook",
        "ex-07" => "Entra audit log: credential or owner added, or consent granted to an app",
        "ex-08" => "Entra service principal sign-in log: an IP address outside the baseline",
        "ex-09" => "Key Vault diagnostic log: a new caller, or bulk reads",
        "ex-10" => "Metric alerts (dynamic threshold) and diagnostic logs: surge in tokens or requests, surge in 401 or 429, new IP address",
        "ex-11" => "Checks that the App Service, Resource Manager, Storage, Key Vault and AI services plans are on. App Service and AI wait for a cost decision and are reported as undecided until then",
        "ex-12" => "One caller successfully deletes 20 or more different resources (mass_delete_threshold_10m) within 10 minutes",
        "ex-13" => "Entra audit log: an administrator role (privileged_directory_roles) is granted; PIM activations and requests are excluded",
        "ex-14" => "Entra audit log: an administrator registers or changes another user's MFA method, or a Temporary Access Pass is registered",
        "ex-15" => "Entra audit log: domain authentication, federation, cross-tenant access or synchronization is changed successfully",
        _ => "",
    }
}

/// Every detection a control can refer to: detectors by `DET-*`, shield rules by id or signature.
fn detection_index() -> Result<HashMap<String, DetectionRef>, String> {
    #[derive(Deserialize)]
    struct Detector {
        id: String,
        rule_id: String,
        title_en: String,
        title_ko: String,
    }
    #[derive(Deserialize)]
    struct DetectorFile {
        detectors: Vec<Detector>,
    }
    #[derive(Deserialize)]
    struct ShieldRule {
        id: String,
        signature_id: String,
        title_en: String,
        title_ko: String,
    }
    #[derive(Deserialize)]
    struct ShieldFile {
        rules: Vec<ShieldRule>,
    }
    let detectors: DetectorFile = serde_json::from_str(DETECTORS_JSON)
        .map_err(|e| format!("mandatory_detector_parse_error:{e}"))?;
    let shield: ShieldFile = serde_json::from_str(SHIELD_RULES_JSON)
        .map_err(|e| format!("mandatory_shield_rule_parse_error:{e}"))?;
    let mut index = HashMap::new();
    for d in detectors.detectors {
        let entry = DetectionRef {
            id: d.id.clone(),
            rule_id: d.rule_id,
            title_en: d.title_en,
            title_ko: d.title_ko,
        };
        index.insert(d.id, entry);
    }
    for r in shield.rules {
        for key in [r.id.clone(), r.signature_id] {
            let entry = DetectionRef {
                id: key.clone(),
                rule_id: r.id.clone(),
                title_en: r.title_en.clone(),
                title_ko: r.title_ko.clone(),
            };
            index.insert(key, entry);
        }
    }
    Ok(index)
}

/// Plain Korean wording of the catalog's short `criteria_ko` notes, by control.
pub(super) fn criteria_ko(id: &str) -> &'static str {
    match id.strip_prefix("fdai.mon.").unwrap_or(id) {
        "al-01" => "배포 파이프라인이 아닌 곳에서 게시 프로필을 내려받을 때",
        "al-02" => "허용 목록에 없는 호출자가 게시 자격 증명을 조회할 때",
        "al-03" => "허용 목록에 없는 호출자가 앱 설정을 조회하거나, 같은 조회가 반복될 때",
        "al-04" => "허용 목록에 없는 호출자나 처음 보는 IP에서 호스트 키를 조회하거나, 10분 안에 조회가 반복될 때",
        "al-05" => "중지해 둔 앱이 시작되거나, 심야(00~06시)에 앱이 시작될 때",
        "al-06" => "소유자나 기여자 역할이 부여되거나, 허용 목록에 없는 호출자가 역할을 할당할 때(허용된 호출자도 주간에만 예외로 인정합니다)",
        "al-07" => "VM, VMSS, Azure Arc 서버에서 원격 명령이 실행되거나 확장이 설치될 때마다",
        "al-08" => "승인하지 않은 구독이나 리전에 AI 서비스가 만들어질 때",
        "al-09" => "앱이나 배포 슬롯이 새로 만들어질 때(이름이 restore-로 시작하는 슬롯 포함)",
        "al-10" => "인터넷 접근을 허용하는 규칙이 생기거나, 공용 IP가 새로 만들어질 때",
        "al-11" => "VM, VMSS, Azure Arc 서버에 Run Command 리소스가 만들어질 때마다",
        "al-12" => "전역 관리자 권한 상승이 일어날 때마다",
        "al-13" => "사용자 지정 역할이 바뀔 때마다",
        "al-14" => "진단 설정, 경보 규칙, 알림 처리 규칙, 알림 그룹이 삭제되거나 바뀔 때마다. CI/CD가 켜진 상태를 유지하는 변경은 제외합니다(탐지를 피하려는 시도일 수 있습니다)",
        "al-15" => "정책 할당이 삭제되거나 적용이 꺼질 때, 정책 예외가 추가될 때, CI/CD가 아닌 호출자가 할당을 바꿀 때",
        "al-16" => "리소스 잠금이 삭제될 때마다",
        "al-17" => "Defender 플랜이 무료(Free)로 바뀔 때",
        "al-18" => "SCM이나 FTP의 기본 인증이 허용(allow=true)으로 바뀔 때",
        "al-19" => "허용 목록에 없는 호출자나 처음 보는 IP에서 Azure OpenAI 키를 조회·재발급하거나, 같은 요청이 반복될 때",
        "al-20" => "승인하지 않은 모델이나 용량으로 Azure OpenAI 모델이 배포될 때",
        "al-21" => "허용 목록에 없는 호출자가 스토리지 키를 조회할 때",
        "al-22" => "허용 목록(allowed_disk_export_callers)에 없는 호출자가 디스크나 스냅샷의 반출 링크를 발급할 때",
        "al-23" => "배포 파이프라인이 아닌 곳에서 AKS 관리자 자격 증명을 조회하거나 원격 명령을 실행할 때",
        "al-24" => "백업이 삭제될 때마다, 그리고 설정 변경으로 일시 삭제(soft delete)가 꺼질 때",
        "al-25" => "Key Vault가 삭제되거나 영구 삭제될 때마다, 그리고 배포 파이프라인이 아닌 곳에서 접근 정책을 바꿀 때",
        "al-26" => "배포 파이프라인이 아닌 곳에서 관리 ID에 외부 연동 자격 증명을 추가할 때",
        "al-27" => "외부 테넌트에 구독 관리 권한을 위임할 때마다(예외 없이 바로 알려 드립니다)",
        "al-28" => "배포 파이프라인이 아닌 곳에서 런북, 웹훅, 배포 스크립트를 바꿀 때",
        "al-29" => "허용 목록에도 없고 배포 파이프라인도 아닌 호출자가 데이터·메시징·레지스트리 키를 조회할 때",
        "al-30" => "WAF나 방화벽 정책, 인터넷으로 나가는 길의 다른 회사 방화벽이 삭제될 때마다, 서브넷이 방화벽을 지나지 않게 바뀔 때, 그리고 WAF가 탐지 모드나 사용 안 함으로 바뀌거나 위협 인텔리전스가 꺼질 때",
        "al-31" => "승인 목록(approved_high_cost_compute_callers)에 없는 호출자가 고비용 VM 크기(high_cost_vm_size_prefixes)를 요청할 때",
        "al-32" => "로그 저장소나 수집 규칙이 삭제되거나 저장된 로그가 제거될 때마다, 그리고 보존 기간이 기준(min_log_retention_days, 기본 30일)보다 짧아질 때",
        "pq-01" => "중지해 둔 앱에 요청이 들어오거나, 심야(00~06시, 한국 시간)에 트래픽·CPU 시간·연결 수가 최근 2주 같은 시간대 평균의 3배 이상으로 늘어날 때(슬롯과 스테이징에도 똑같이 적용됩니다)",
        "pq-02" => "승인하지 않은 슬롯이나 restore-로 시작하는 슬롯, App Service용 서브넷 위임(Microsoft.Web/serverFarms), 새로 켜진 기본 인증, 인터넷에 열린 NSG·SQL 방화벽 규칙, 새 공용 IP가 발견될 때(배포 파이프라인이 아닌 곳에서 바꾼 경우 우선순위를 높입니다)",
        "pq-03" => "배포 파이프라인이 아닌 곳에서 앱이 배포될 때(zip, Kudu, 파일 쓰기). 매주 한 번 WEBSITE_RUN_FROM_PACKAGE 값이 1이 아니거나 SCM 기본 인증이 켜진 앱도 정리해 보여 드립니다. 원하시면 Kudu 파일, WebJobs, 프로세스, 추적 기록까지 살펴보도록 켤 수 있습니다.",
        "ex-01" => "짧은 시간에 여러 지역이나 IP에서 로그인하거나, 여러 번 실패한 뒤 성공하거나, 물리적으로 불가능한 이동이 보일 때",
        "ex-02" => "조건부 액세스로 MFA를 요구하는데도 MFA 없이 로그인에 성공했을 때",
        "ex-03" => "허용 목록에 없는 호출자나 처음 보는 IP에서 키를 조회하거나, 10분 안에 반복하거나, 역할을 할당받은 직후 조회할 때",
        "ex-04" => "허용 목록에 없는 목적지와 통신하거나, 많은 데이터를 한꺼번에 내보낼 때, 또는 방화벽이 위협을 찾았을 때(Azure Firewall과 다른 회사 방화벽 로그, VNet 흐름 로그, DNS, NAT 기록을 함께 살펴봅니다)",
        "ex-05" => "우선순위가 높은 이벤트가 생길 때마다 Action Group을 통해 Teams와 SMS로 보내 드립니다.",
        "ex-06" => "사용량이나 예산이 기준을 넘을 때. 필요하면 승인을 거쳐 비용 차단 런북을 실행할 수 있습니다.",
        "ex-07" => "Entra 감사 로그에서 자격 증명이나 소유자가 추가되거나, 앱 동의가 이루어진 기록이 보일 때",
        "ex-08" => "서비스 주체가 평소에 쓰지 않던 IP에서 로그인할 때",
        "ex-09" => "처음 보는 호출자가 Key Vault 비밀을 조회하거나, 한꺼번에 많이 조회할 때",
        "ex-10" => "토큰이나 요청이 갑자기 늘거나, 401·429 오류가 급증하거나, 처음 보는 IP에서 사용할 때",
        "ex-11" => "App Service, Resource Manager, Storage, Key Vault, AI 서비스의 Defender 플랜이 켜져 있는지 확인합니다. App Service와 AI는 비용을 검토해 켜기로 정하기 전까지 판단 보류로 표시합니다.",
        "ex-12" => "한 호출자가 10분 안에 서로 다른 리소스를 20개(mass_delete_threshold_10m) 이상 삭제했을 때",
        "ex-13" => "Entra에서 관리자 역할(privileged_directory_roles)이 부여될 때(PIM 활성화와 요청 기록은 제외합니다)",
        "ex-14" => "관리자가 다른 사용자의 MFA 수단을 등록하거나 바꿀 때, 또는 임시 액세스 패스(TAP)를 등록할 때",
        "ex-15" => "도메인 인증, 페더레이션, 테넌트 간 액세스나 동기화 설정이 실제로 바뀌었을 때",
        _ => "",
    }
}

fn parse_catalog(raw: &str) -> Result<Vec<MandatoryDefinition>, String> {
    let file: CatalogFile =
        serde_json::from_str(raw).map_err(|e| format!("mandatory_catalog_parse_error:{e}"))?;
    if file.catalog_id != "fdai.subscription-security.mandatory" {
        return Err(String::from("mandatory_catalog_unexpected_id"));
    }
    let mut controls = file.controls;
    let index = detection_index()?;
    for control in &mut controls {
        control.detections = control
            .existing_det_refs
            .iter()
            .filter_map(|id| index.get(id).cloned())
            .collect();
        if control.criteria_en.is_empty() {
            control.criteria_en = criteria_en(&control.id).to_string();
        }
        let plain = criteria_ko(&control.id);
        if !plain.is_empty() {
            control.criteria_ko = plain.to_string();
        }
    }
    Ok(controls)
}

pub(super) fn mandatory_definitions() -> Result<&'static [MandatoryDefinition], &'static str> {
    static DEFINITIONS: OnceLock<Result<Vec<MandatoryDefinition>, String>> = OnceLock::new();
    match DEFINITIONS.get_or_init(|| parse_catalog(CATALOG_JSON)) {
        Ok(list) => Ok(list),
        Err(reason) => Err(reason),
    }
}

pub(super) async fn api_governance_mandatory_controls() -> Response {
    match mandatory_definitions() {
        Ok(controls) => {
            let count = |tier| controls.iter().filter(|c| c.tier == tier).count();
            json_no_store_response(json!({
                "total": controls.len(),
                "tiers": { "core": count(Tier::Core), "extended": count(Tier::Extended) },
                "controls": controls,
            }))
        }
        Err(reason) => json_no_store_status(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "mandatory_catalog_unavailable", "reason": reason }),
        ),
    }
}
