// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_dispositionrecord` split from `advisor`.

#[allow(unused_imports)]
use super::*;

pub const FORMULA_VERSION: &str = "fdai-advisor-score-v1.2";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DispositionRecord {
    pub customer_state: String, // open | manually_completed | effect_verified | postponed | dismissed | in_remediation
    pub reason: String,
    pub postponed_until: Option<String>,
    pub updated_at: String,
    pub updated_by: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdvisorConfigState {
    pub excluded_resource_groups: Vec<String>,
    pub low_cpu_threshold_p95: u32, // 5 | 10 | 15 | 20
    pub lookback_days: u32,         // 7 | 14 | 30 | 60
    pub ri_term: String,            // P1Y | P3Y
    pub min_monthly_savings_usd: f64,
    pub environment_profile: String, // balanced | prod_strict | dev_cost_first
    pub updated_at: String,
}

impl Default for AdvisorConfigState {
    fn default() -> Self {
        Self {
            excluded_resource_groups: Vec::new(),
            low_cpu_threshold_p95: 5,
            lookback_days: 30,
            ri_term: "P3Y".to_string(),
            min_monthly_savings_usd: 0.0,
            environment_profile: "balanced".to_string(),
            updated_at: now_iso(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdvisorAlertItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub signal: String,
    pub scope: String,
    pub category: String,
    pub subcategory: String,
    pub impact: String,
    pub rule_id: Option<String>,
    pub action_group: String,
    pub channels: Vec<String>,
    pub steward_escalation: bool,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdvisorDigestItem {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub categories: Vec<String>,
    pub frequency: String, // weekly | biweekly | monthly | custom_cron
    pub cron_expression: String,
    pub timezone: String,
    pub locale: String,  // ko | en
    pub persona: String, // executive | engineering | finops
    pub channels: Vec<String>,
    pub enabled: bool,
    pub next_run_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdvisorAssessmentItem {
    pub id: String,
    pub name: String,
    pub framework: String, // azure-waf | azure-wara | azure-caf | azure-mcsb | finops
    pub workload: String,
    pub status: String, // in_progress | completed
    pub auto_checked: usize,
    pub manual_receipts: usize,
    pub recommendations_found: usize,
    pub score_pct: Option<f64>,
    pub last_refreshed_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FeedbackItem {
    pub rule_id: String,
    pub helpful: bool,
    pub reason: String,
    pub recorded_at: String,
}

pub(super) struct CachedDbRaw {
    pub(super) fetched_at: Instant,
    pub(super) snapshot_id: Option<String>,
    pub(super) latest_seen: String,
    pub(super) resources: Vec<LiveResource>,
    pub(super) rg_counts: BTreeMap<String, usize>,
    pub(super) rtype_set: BTreeSet<String>,
    pub(super) neighbors_map: HashMap<String, Vec<Value>>,
    pub(super) audit_changes: Vec<Value>,
    /// Newest billed day per resource id in lower case.
    pub(super) daily_costs: HashMap<String, DailyCost>,
}

/// One complete billed day of one resource, as Core stored it from Cost Management.
#[derive(Clone, Debug)]
pub(super) struct DailyCost {
    pub(super) usd: f64,
    pub(super) day: String,
}

pub(super) static DB_RAW_CACHE: OnceLock<tokio::sync::RwLock<Option<Arc<CachedDbRaw>>>> =
    OnceLock::new();
pub(super) const DB_CACHE_TTL: Duration = Duration::from_secs(20);

pub(super) fn db_raw_cache() -> &'static tokio::sync::RwLock<Option<Arc<CachedDbRaw>>> {
    DB_RAW_CACHE.get_or_init(|| tokio::sync::RwLock::new(None))
}

#[derive(Default)]
pub(super) struct AdvisorRuntimeOverlay {
    pub(super) dispositions: HashMap<String, DispositionRecord>, // key = "{rule_id}||{resource_id}"
    pub(super) config: Option<AdvisorConfigState>,
    pub(super) alerts: Vec<AdvisorAlertItem>,
    pub(super) digests: Vec<AdvisorDigestItem>,
    pub(super) assessments: Vec<AdvisorAssessmentItem>,
    pub(super) feedback: Vec<FeedbackItem>,
    pub(super) seeded: bool,
}

pub const MAX_OVERLAY_ITEMS: usize = 256;
pub const MAX_DISPOSITIONS: usize = 2_048;
pub const MAX_FEEDBACK_ITEMS: usize = 1_024;
pub const MIN_GOVERNANCE_REASON_LEN: usize = 8;
pub const BLAST_RADIUS_MAX_TARGETS: usize = 20;

pub(super) static OVERLAY: OnceLock<RwLock<AdvisorRuntimeOverlay>> = OnceLock::new();

pub(super) fn overlay() -> &'static RwLock<AdvisorRuntimeOverlay> {
    OVERLAY.get_or_init(|| {
        let mut st = AdvisorRuntimeOverlay::default();
        seed_defaults(&mut st);
        RwLock::new(st)
    })
}

pub(super) fn read_overlay() -> std::sync::RwLockReadGuard<'static, AdvisorRuntimeOverlay> {
    overlay().read().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn write_overlay() -> std::sync::RwLockWriteGuard<'static, AdvisorRuntimeOverlay> {
    overlay().write().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn seed_defaults(st: &mut AdvisorRuntimeOverlay) {
    if st.seeded {
        return;
    }
    st.seeded = true;
    st.config = Some(AdvisorConfigState::default());
    // Honest empty live collections: never fabricate synthetic assessments or fake scores.
    st.alerts = Vec::new();
    st.digests = Vec::new();
    st.assessments = Vec::new();
}

pub fn days_until_iso_date(ymd: &str) -> Option<i64> {
    let parts: Vec<&str> = ymd.trim().split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let y: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let d: i64 = parts[2].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let target_days = era * 146_097 + doe - 719_468;
    let now_days = (now_epoch_s() / 86_400) as i64;
    Some(target_days - now_days)
}

pub fn is_postponement_active(postponed_until: Option<&str>, now_utc_iso: &str) -> bool {
    match postponed_until {
        Some(until) if !until.trim().is_empty() => until > now_utc_iso,
        _ => false,
    }
}

pub fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Seconds since 1970 as ISO 8601 in UTC.
pub fn epoch_iso(secs: u64) -> String {
    format_epoch_iso(secs)
}

pub fn now_iso() -> String {
    let secs = now_epoch_s();
    format_epoch_iso(secs)
}

pub(super) fn format_epoch_iso(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let h = rem / 3_600;
    let m = (rem % 3_600) / 60;
    let s = rem % 60;
    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if mo <= 2 { y + 1 } else { y };
    format!("{year:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

#[derive(Clone, Debug)]
pub(super) struct LiveResource {
    pub(super) resource_id: String,
    pub(super) resource_type: String,
    pub(super) name: String,
    pub(super) resource_group: String,
    pub(super) location: String,
    pub(super) last_seen: String,
    pub(super) doc: Value,
    pub(super) props: Value,
    pub(super) tags: Value,
    pub(super) sku_name: String,
    pub(super) sku_tier: String,
    pub(super) status: String,
    pub(super) zones: Vec<String>,
}

#[derive(Clone, Debug)]
pub(super) struct RuleMeta {
    pub(super) id: &'static str,
    pub(super) pillar: &'static str,
    pub(super) subcategory: &'static str,
    pub(super) title_ko: &'static str,
    pub(super) title_en: &'static str,
    pub(super) description_ko: &'static str,
    pub(super) benefits_ko: &'static str,
    pub(super) remediation_ko: &'static str,
    pub(super) learn_more_url: &'static str,
    pub(super) impact: &'static str, // high | medium | low
    pub(super) owner_agent: &'static str,
    pub(super) action_type_ref: &'static str,
    pub(super) action_label_ko: &'static str,
    pub(super) automation_mode: &'static str, // fix_pr | hil_guided_fix | shadow_simulation | manual_guidance
    pub(super) risk_tier: &'static str,       // A0 | A1 | A2 | A3
    pub(super) downtime_class: &'static str, // zero_downtime | restart_required | redeploy_required
    pub(super) waf_ref: &'static str,
    pub(super) cost_implication_tier: &'static str, // no_cost_impact | low | medium | high | unknown
    pub(super) cost_factors: &'static [&'static str],
    pub(super) reliability_tradeoff_ko: &'static str,
    pub(super) odin_verdict_ko: &'static str,
    pub(super) retirement_date: Option<&'static str>,
    pub(super) retirement_days_left: Option<i64>,
    pub(super) replacement_target: Option<&'static str>,
    pub(super) target_resource_label_ko: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvaluatedResourceInstance {
    pub resource_id: String,
    pub resource_name: String,
    pub resource_type: String,
    pub resource_group: String,
    pub location: String,
    pub environment: String,
    pub workload: String,
    pub cluster_key: Option<String>,
    pub platform_state: String,   // active | compliant
    pub customer_state: String, // open | manually_completed | effect_verified | postponed | dismissed | in_remediation
    pub effective_bucket: String, // active | completed | postponed | dismissed
    pub disposition_reason: Option<String>,
    pub postponed_until: Option<String>,
    /// `None` when the console holds no measured cost for this resource. It is never a zero.
    pub yearly_savings_usd: Option<f64>,
    pub created_at: String,
    pub last_updated: String,
    pub evidence: Value,
    pub neighbors_count: usize,
    pub neighbors: Vec<Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvaluatedRuleSummary {
    pub id: String,
    pub pillar: String,
    pub subcategory: String,
    pub title_ko: String,
    pub title_en: String,
    pub description_ko: String,
    pub benefits_ko: String,
    pub remediation_ko: String,
    pub learn_more_url: String,
    pub impact: String,
    pub owner_agent: String,
    pub action_type_ref: String,
    pub action_label_ko: String,
    pub automation_mode: String,
    pub risk_tier: String,
    pub downtime_class: String,
    pub waf_ref: String,
    pub cost_implication_tier: String,
    pub cost_factors: Vec<String>,
    pub reliability_tradeoff_ko: String,
    pub odin_verdict_ko: String,
    pub retirement_date: Option<String>,
    pub retirement_days_left: Option<i64>,
    pub replacement_target: Option<String>,
    pub pricing_basis: Option<String>,
    pub estimate_basis: String,
    pub target_resource_label_ko: String,
    pub active_count: usize,
    pub completed_count: usize,
    pub postponed_count: usize,
    pub dismissed_count: usize,
    pub total_evaluated: usize,
    pub completion_pct: f64,
    pub potential_score_increase_pct: f64,
    /// Sum of the measured savings of active resources; `None` when none is measured.
    pub total_yearly_savings_usd: Option<f64>,
    /// Active cost findings whose saving is not measured, so the total above is a partial sum.
    pub savings_unmeasured_count: usize,
    pub last_refreshed_at: String,
    pub cluster_hints: Vec<Value>,
    pub instances: Vec<EvaluatedResourceInstance>,
}

#[derive(Clone, Debug)]
pub struct EvaluationSnapshot {
    pub measured: bool,
    pub reason: Option<String>,
    pub snapshot_id: Option<String>,
    pub observed_at: String,
    pub cache_age_seconds: u64,
    pub total_inventory_resources: usize,
    pub excluded_resources_count: usize,
    pub resource_groups: Vec<Value>,
    pub resource_types: Vec<String>,
    pub rules: Vec<EvaluatedRuleSummary>,
    pub overall_score_pct: Option<f64>,
    pub pillar_scores: BTreeMap<String, Value>,
    pub audit_changes: Vec<Value>,
    pub config: AdvisorConfigState,
}

pub(super) fn rule_catalog() -> &'static [RuleMeta] {
    static RULES: &[RuleMeta] = &[
        // ── RELIABILITY (10) ──
        RuleMeta {
            id: "adv.rel.vm-availability-zones",
            pillar: "reliability",
            subcategory: "availability_zones",
            title_ko: "가상 머신을 여러 가용성 영역에 나눠 배치",
            title_en: "Place virtual machines in availability zones",
            description_ko: "한 데이터센터에만 있는 VM은 그곳에 장애가 나면 함께 멈춥니다. 가용성 영역은 전력·냉각·네트워크가 분리된 데이터센터 묶음입니다.",
            benefits_ko: "가용성 영역 하나에 장애가 나도 서비스를 계속할 수 있습니다.",
            remediation_ko: "VM을 가용성 영역에 배치하거나, 여러 영역을 쓰는 VM 확장 집합으로 옮기세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-machines/move-virtual-machines-regional-zonal-portal",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-zone-redundancy",
            action_label_ko: "가용성 영역으로 옮기기",
            automation_mode: "fix_pr",
            risk_tier: "A3",
            downtime_class: "redeploy_required",
            waf_ref: "WAF RE:05 / WARA-VM-01",
            cost_implication_tier: "medium",
            cost_factors: &[
                "VM을 여러 대 두면 그만큼 VM 비용이 늘어납니다.",
                "영역 사이의 통신에 요금이 나올 수 있습니다.",
            ],
            reliability_tradeoff_ko: "VM을 다시 배포해야 하므로 작업 시간을 따로 잡으세요.",
            odin_verdict_ko: "운영 VM부터 적용하고, 임시 CI VM은 생성 템플릿에서 한 번에 바꾸는 것이 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "가상 머신",
        },
        RuleMeta {
            id: "adv.rel.vmss-zone-resiliency",
            pillar: "reliability",
            subcategory: "availability_zones",
            title_ko: "VM 확장 집합을 여러 영역에 고르게 배치하고 상태 확인 켜기",
            title_en: "Spread scale sets across zones and turn on health checks",
            description_ko: "VM이 한 영역에 몰려 있거나 상태 확인이 없으면 자동 복구와 무중단 업데이트가 실패할 수 있습니다.",
            benefits_ko: "영역 장애 때 VM을 자동으로 다시 배치하고, 비정상 VM을 교체합니다.",
            remediation_ko: "VM 확장 집합에서 영역 균형 배치(zoneBalance)와 애플리케이션 상태 확인을 켜세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-machine-scale-sets/virtual-machine-scale-sets-health-extension",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-zone-redundancy",
            action_label_ko: "영역 균형 배치와 상태 확인 켜기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF RE:05 / WARA-VMSS-02",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["VM 수가 같으면 나눠 배치해도 추가 비용이 없습니다."],
            reliability_tradeoff_ko: "영역 장애가 나면 자동으로 복구됩니다.",
            odin_verdict_ko: "비용이 들지 않으므로 먼저 적용하는 것이 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "VM 확장 집합",
        },
        RuleMeta {
            id: "adv.rel.nat-gateway-zones",
            pillar: "reliability",
            subcategory: "availability_zones",
            title_ko: "NAT Gateway를 여러 영역에 두어 외부 연결 끊김 방지",
            title_en: "Make NAT Gateway zone redundant so outbound traffic keeps working",
            description_ko: "NAT Gateway가 한 영역에만 있으면 그 영역에 장애가 났을 때 서브넷 전체가 외부로 나가지 못합니다.",
            benefits_ko: "한 영역에 장애가 나도 외부 연결이 유지됩니다.",
            remediation_ko: "NAT Gateway를 영역 중복으로 구성하거나 영역마다 따로 두세요.",
            learn_more_url: "https://learn.microsoft.com/azure/nat-gateway/nat-availability-zones",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-zone-redundancy",
            action_label_ko: "NAT Gateway 영역 중복 구성",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF RE:05 / WARA-NET-03",
            cost_implication_tier: "low",
            cost_factors: &["NAT Gateway를 영역마다 두면 시간당 요금이 조금 늘어납니다."],
            reliability_tradeoff_ko: "한 곳의 장애로 외부 연결이 모두 끊기는 일을 막습니다.",
            odin_verdict_ko: "한 곳이 멈추면 전체가 끊기는 경로를 없애므로 먼저 적용하는 것이 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "NAT 게이트웨이",
        },
        RuleMeta {
            id: "adv.rel.storage-zone-redundancy",
            pillar: "reliability",
            subcategory: "availability_zones",
            title_ko: "스토리지 데이터를 여러 영역에 복제(ZRS)",
            title_en: "Replicate storage data across zones (ZRS)",
            description_ko: "LRS 스토리지는 데이터를 한 데이터센터에만 복제하므로, 그곳에 장애가 나면 접근하지 못할 수 있습니다.",
            benefits_ko: "데이터센터 하나에 장애가 나도 데이터를 계속 읽고 쓸 수 있습니다.",
            remediation_ko: "스토리지 계정의 복제 방식을 LRS에서 ZRS 또는 GZRS로 바꾸세요.",
            learn_more_url: "https://learn.microsoft.com/azure/storage/common/redundancy-migration",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-zone-redundancy",
            action_label_ko: "영역 중복 저장(ZRS)으로 바꾸기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF RE:06 / WARA-STG-01",
            cost_implication_tier: "medium",
            cost_factors: &["저장 단가가 한 곳에만 복제할 때(LRS)보다 약 25% 비쌉니다."],
            reliability_tradeoff_ko: "서비스를 멈추지 않고 전환할 수 있습니다.",
            odin_verdict_ko: "상태 저장·빌드 결과물·백업용 계정부터 바꾸고, 임시 계정은 예외로 둘지 검토하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "스토리지 계정",
        },
        RuleMeta {
            id: "adv.rel.storage-soft-delete",
            pillar: "reliability",
            subcategory: "backup_and_dr",
            title_ko: "지운 Blob을 되살릴 수 있게 일시 삭제와 버전 관리 켜기",
            title_en: "Turn on soft delete and versioning so deleted blobs can be restored",
            description_ko: "일시 삭제(Soft Delete)가 꺼져 있으면 실수나 공격으로 지워진 데이터를 되살릴 수 없습니다.",
            benefits_ko: "보존 기간 안에는 지우거나 덮어쓴 Blob을 바로 복구할 수 있습니다.",
            remediation_ko: "Blob과 컨테이너의 일시 삭제를 켜고, 보존 기간을 7일 이상으로 정하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/storage/blobs/soft-delete-blob-overview",
            impact: "medium",
            owner_agent: "Vidar",
            action_type_ref: "remediate.enable-backup-protection",
            action_label_ko: "일시 삭제 켜기",
            automation_mode: "hil_guided_fix",
            risk_tier: "A1",
            downtime_class: "zero_downtime",
            waf_ref: "WAF RE:09 / WARA-STG-04",
            cost_implication_tier: "low",
            cost_factors: &["지운 데이터를 보관하는 동안 그만큼 저장 비용이 나옵니다."],
            reliability_tradeoff_ko: "서비스가 멈추지 않습니다.",
            odin_verdict_ko: "비용이 적고 서비스도 멈추지 않으니 바로 적용하는 것이 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "스토리지 계정",
        },
        RuleMeta {
            id: "adv.rel.cae-zone-redundancy",
            pillar: "reliability",
            subcategory: "availability_zones",
            title_ko: "Container Apps 환경을 여러 영역에서 실행",
            title_en: "Run the Container Apps environment in several zones",
            description_ko: "영역 중복이 꺼진 Container Apps 환경은 한 영역에 장애가 나면 그 안의 앱이 모두 멈출 수 있습니다.",
            benefits_ko: "앱을 3개 영역에 나눠 실행해 장애를 견딥니다.",
            remediation_ko: "전용 서브넷을 준비하고 영역 중복(zoneRedundant)을 켠 환경을 새로 만드세요.",
            learn_more_url: "https://learn.microsoft.com/azure/container-apps/reliability",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-zone-redundancy",
            action_label_ko: "영역 중복 환경으로 옮기기",
            automation_mode: "fix_pr",
            risk_tier: "A3",
            downtime_class: "redeploy_required",
            waf_ref: "WAF RE:05 / WARA-ACA-01",
            cost_implication_tier: "medium",
            cost_factors: &["앱마다 복제본을 2개 이상 두면 그만큼 비용이 늘어납니다."],
            reliability_tradeoff_ko: "환경을 새로 만들어야 합니다. 새 환경을 먼저 띄운 뒤 트래픽을 옮기세요.",
            odin_verdict_ko: "운영 환경부터 적용하고, 새 환경으로 옮길 변경 작업 시간을 잡으세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "Container Apps 환경",
        },
        RuleMeta {
            id: "adv.rel.aks-availability-zones",
            pillar: "reliability",
            subcategory: "availability_zones",
            title_ko: "AKS 노드를 여러 영역에 나누고 가동률 보장 등급 쓰기",
            title_en: "Spread AKS nodes across zones and use a tier with an uptime SLA",
            description_ko: "AKS가 무료(Free) 등급이거나 노드가 한 영역에 몰려 있으면 API 서버와 노드의 가용성을 보장받지 못합니다.",
            benefits_ko: "API 서버에 99.95% 가동률 보장이 적용되고, 영역 장애의 영향이 줄어듭니다.",
            remediation_ko: "AKS를 Standard 등급으로 올리고, 여러 영역을 쓰는 노드 풀을 만드세요.",
            learn_more_url: "https://learn.microsoft.com/azure/aks/availability-zones",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-zone-redundancy",
            action_label_ko: "AKS 영역 분산과 Standard 등급",
            automation_mode: "fix_pr",
            risk_tier: "A3",
            downtime_class: "zero_downtime",
            waf_ref: "WAF RE:05 / WARA-AKS-01",
            cost_implication_tier: "low",
            cost_factors: &["Standard 등급은 클러스터마다 시간당 $0.10이 나옵니다."],
            reliability_tradeoff_ko: "새 노드 풀을 추가한 뒤 작업을 옮기면 서비스를 멈추지 않고 바꿀 수 있습니다.",
            odin_verdict_ko: "운영 클러스터부터 적용하세요. 데모·실험용 클러스터는 예외로 둘 수 있습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "Kubernetes 서비스",
        },
        RuleMeta {
            id: "adv.rel.disk-zone-alignment",
            pillar: "reliability",
            subcategory: "availability_zones",
            title_ko: "디스크를 VM과 같은 가용성 영역에 두기",
            title_en: "Keep managed disks in the same zone as their virtual machine",
            description_ko: "영역이 지정되지 않은 LRS 디스크는 데이터센터 장애에 약합니다. VM과 영역이 다르면 복구와 성능도 나빠질 수 있습니다.",
            benefits_ko: "영역 장애가 나도 디스크를 복구하기 쉬워집니다.",
            remediation_ko: "스냅샷을 만든 뒤 ZRS 디스크로 바꾸거나 VM과 같은 영역에 디스크를 다시 만드세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-machines/disks-redundancy",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-zone-redundancy",
            action_label_ko: "디스크 영역 맞추기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "restart_required",
            waf_ref: "WAF RE:06 / WARA-DISK-01",
            cost_implication_tier: "low",
            cost_factors: &["ZRS 디스크는 저장 단가가 조금 비쌉니다."],
            reliability_tradeoff_ko: "디스크를 교체할 때 VM을 잠시 재시작해야 합니다.",
            odin_verdict_ko: "데이터를 오래 보관하는 디스크부터 적용하고, 임시 CI 디스크는 생성 템플릿에서 바꾸세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "관리 디스크",
        },
        RuleMeta {
            id: "adv.rel.vnet-nat-gateway",
            pillar: "reliability",
            subcategory: "network_resilience",
            title_ko: "서브넷의 외부 연결에 NAT Gateway 쓰기",
            title_en: "Use NAT Gateway for outbound traffic of subnets",
            description_ko: "Azure의 기본 외부 연결은 단계적으로 없어질 예정입니다. 여러 서비스가 함께 쓰면 연결 포트(SNAT)가 모자라 외부 API 호출이 실패할 수 있습니다.",
            benefits_ko: "외부로 나가는 IP가 고정되고, IP마다 64,512개의 연결 포트를 쓸 수 있습니다.",
            remediation_ko: "워크로드 서브넷에 Standard NAT Gateway를 연결하세요. 프라이빗 엔드포인트 전용 서브넷은 제외합니다.",
            learn_more_url: "https://learn.microsoft.com/azure/nat-gateway/nat-overview",
            impact: "medium",
            owner_agent: "Heimdall",
            action_type_ref: "ops.upsert-network-rule",
            action_label_ko: "서브넷에 NAT Gateway 연결",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF RE:05 / WARA-NET-07",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["이미 있는 NAT Gateway를 함께 쓰면 시간당 요금이 늘지 않습니다."],
            reliability_tradeoff_ko: "외부 연결이 더 안정됩니다.",
            odin_verdict_ko: "포트 부족으로 인한 장애를 막도록 워크로드 서브넷에 적용하는 것이 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "가상 네트워크 서브넷",
        },
        RuleMeta {
            id: "adv.rel.app-service-zone",
            pillar: "reliability",
            subcategory: "availability_zones",
            title_ko: "App Service를 여러 영역에서 실행",
            title_en: "Run App Service in several zones",
            description_ko: "영역 중복이 꺼진 App Service 플랜은 데이터센터에 장애가 나면 웹·함수 앱이 모두 멈출 수 있습니다.",
            benefits_ko: "앱을 3개 영역에 나눠 실행해 장애를 견딥니다.",
            remediation_ko: "영역 중복을 지원하는 플랜(Premium v3 또는 Flex Consumption)으로 바꾸고 영역 중복을 켜세요.",
            learn_more_url: "https://learn.microsoft.com/azure/reliability/reliability-app-service",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-zone-redundancy",
            action_label_ko: "영역 중복 지원 요금제로 바꾸기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF RE:05 / WARA-APP-01",
            cost_implication_tier: "medium",
            cost_factors: &["인스턴스 2~3개 이상의 요금이 나올 수 있습니다."],
            reliability_tradeoff_ko: "앱의 가용성이 높아집니다.",
            odin_verdict_ko: "운영 중인 웹·함수 앱부터 바꾸세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "App Service 플랜",
        },
        // ── SERVICE RETIREMENTS (3) ──
        RuleMeta {
            id: "adv.ret.keyvault-api-2026",
            pillar: "reliability",
            subcategory: "service_retirement",
            title_ko: "Key Vault 이전 API(2026-02-01 이전)를 새 버전으로 바꾸기",
            title_en: "Move Key Vault calls to API version 2026-02-01 or later",
            description_ko: "2026-02-01 이전 버전의 Key Vault API는 지원이 끝날 예정입니다. SDK와 배포 템플릿을 새 버전으로 바꿔야 합니다.",
            benefits_ko: "지원이 끝난 뒤 비밀 값과 인증서를 읽지 못해 서비스가 멈추는 일을 막습니다.",
            remediation_ko: "Key Vault를 호출하는 SDK, Terraform azurerm, ARM/Bicep의 API 버전을 2026-02-01 이상으로 올리세요.",
            learn_more_url: "https://learn.microsoft.com/azure/key-vault/general/overview",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "tool.open-fix-pr",
            action_label_ko: "Key Vault API 버전 올리기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF RE:01 / Retirement",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["API 버전을 올려도 추가 비용이 없습니다."],
            reliability_tradeoff_ko: "바꾸지 않으면 지원 종료일 뒤에 비밀 값을 읽지 못합니다.",
            odin_verdict_ko: "기한을 꼭 지켜야 합니다. 비용 영향은 없으니 코드 수정과 호출 로그 점검을 바로 시작하세요.",
            retirement_date: Some("2026-12-31"),
            retirement_days_left: Some(34),
            replacement_target: Some("Key Vault API 2026-02-01+"),
            target_resource_label_ko: "Key Vault",
        },
        RuleMeta {
            id: "adv.ret.logs-ingestion-api",
            pillar: "reliability",
            subcategory: "service_retirement",
            title_ko: "로그 수집을 새 API(Logs Ingestion API)로 바꾸기",
            title_en: "Move log ingestion to the Logs Ingestion API",
            description_ko: "기존 HTTP Data Collector API의 지원이 끝납니다. 데이터 수집 규칙(DCR)을 쓰는 Logs Ingestion API로 바꾸지 않으면 사용자 지정 로그 수집이 중단됩니다.",
            benefits_ko: "로그 수집이 끊기지 않고, 필요 없는 로그를 걸러 비용도 줄일 수 있습니다.",
            remediation_ko: "Log Analytics 작업 영역에 데이터 수집 규칙(DCR)과 수집 엔드포인트를 연결하고, 로그를 보내는 프로그램을 새 API로 바꾸세요.",
            learn_more_url: "https://learn.microsoft.com/azure/azure-monitor/logs/logs-ingestion-api-overview",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-diagnostic-settings",
            action_label_ko: "새 로그 수집 API로 옮기기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF OE:07 / Retirement",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["필요 없는 로그를 걸러 내면 수집 비용이 줄어들 수 있습니다."],
            reliability_tradeoff_ko: "바꾸지 않으면 모니터링과 감사 로그가 끊깁니다.",
            odin_verdict_ko: "데이터 수집 규칙(DCR)에 연결되지 않은 작업 영역부터 바꾸세요.",
            retirement_date: Some("2026-12-15"),
            retirement_days_left: Some(18),
            replacement_target: Some("Azure Monitor Logs Ingestion API (DCR)"),
            target_resource_label_ko: "Log Analytics 작업 영역",
        },
        RuleMeta {
            id: "adv.ret.basic-network-sku",
            pillar: "reliability",
            subcategory: "service_retirement",
            title_ko: "Basic 등급 공용 IP와 Load Balancer를 Standard로 올리기",
            title_en: "Upgrade Basic public IPs and load balancers to Standard",
            description_ko: "Basic 등급의 공용 IP와 Load Balancer는 가용성 영역을 지원하지 않으며, 지원이 끝나는 대상입니다.",
            benefits_ko: "지원 종료로 네트워크가 끊기는 일을 막고, 가용성 영역을 쓸 수 있습니다.",
            remediation_ko: "Basic 등급의 공용 IP와 Load Balancer를 Standard 등급으로 올리세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-network/ip-services/public-ip-basic-upgrade-guidance",
            impact: "high",
            owner_agent: "Heimdall",
            action_type_ref: "ops.upsert-network-rule",
            action_label_ko: "Standard 등급으로 올리기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "restart_required",
            waf_ref: "WAF RE:05 / Retirement",
            cost_implication_tier: "low",
            cost_factors: &["Standard 공용 IP는 시간당 적은 요금이 나옵니다."],
            reliability_tradeoff_ko: "지원이 끝나기 전에 바꿔야 합니다.",
            odin_verdict_ko: "남아 있는 Basic 리소스의 전환 일정을 바로 정하세요.",
            retirement_date: Some("2027-03-31"),
            retirement_days_left: Some(124),
            replacement_target: Some("Standard SKU Public IP / Load Balancer"),
            target_resource_label_ko: "네트워크 리소스",
        },
        // ── COST (6) ──
        RuleMeta {
            id: "adv.cost.vm-rightsizing",
            pillar: "cost",
            subcategory: "right_sizing",
            title_ko: "적게 쓰는 가상 머신의 크기 줄이기와 자동 종료",
            title_en: "Resize or shut down virtual machines with little use",
            description_ko: "CPU 사용률이 기준보다 낮거나 오래 쓰지 않은 VM입니다. 크기를 줄이거나 쓰지 않는 시간에 끄면 비용이 줄어듭니다.",
            benefits_ko: "쓰지 않는 VM 비용과 탄소 배출이 줄어듭니다.",
            remediation_ko: "운영용이 아닌 VM에는 자동 종료 일정을 설정하고, 계속 쓰는 VM은 사용량에 맞는 크기로 바꾸세요.",
            learn_more_url: "https://learn.microsoft.com/azure/advisor/advisor-cost-recommendations",
            impact: "high",
            owner_agent: "Njord",
            action_type_ref: "remediate.right-size",
            action_label_ko: "VM 크기 줄이기와 자동 종료",
            automation_mode: "hil_guided_fix",
            risk_tier: "A2",
            downtime_class: "restart_required",
            waf_ref: "WAF CO:07 / FinOps",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["절감액은 아직 측정하지 않습니다. 실제 사용량과 계약 단가로 확인하세요."],
            reliability_tradeoff_ko: "사용량이 갑자기 늘어나는 시간대가 있는지 먼저 확인하세요.",
            odin_verdict_ko: "개발·실험용 VM부터 적용하는 것이 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "가상 머신",
        },
        RuleMeta {
            id: "adv.cost.vm-reserved-instance",
            pillar: "cost",
            subcategory: "commitments",
            title_ko: "계속 켜 두는 VM의 예약 할인 검토",
            title_en: "Consider reservations for virtual machines that always run",
            description_ko: "계속 켜 두는 VM과 AKS 노드는 1년 또는 3년 예약을 사면 종량제보다 단가가 낮습니다.",
            benefits_ko: "성능은 그대로 두고 계속 켜 두는 VM의 고정비를 줄입니다.",
            remediation_ko: "1년과 3년 약정, 최근 7일·30일·60일 사용량을 비교한 뒤 예약 구매를 승인하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/cost-management-billing/reservations/save-compute-costs-reservations",
            impact: "high",
            owner_agent: "Njord",
            action_type_ref: "tool.open-fix-pr",
            action_label_ko: "VM 예약 할인 검토",
            automation_mode: "manual_guidance",
            risk_tier: "A3",
            downtime_class: "zero_downtime",
            waf_ref: "WAF CO:05 / FinOps",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &[
                "절감액은 아직 측정하지 않습니다. 실제 사용량과 계약 단가로 확인하세요.",
                "약정한 만큼 꾸준히 써야 할인 효과가 있습니다. 중도 해지와 교환 조건을 확인하세요.",
            ],
            reliability_tradeoff_ko: "결제 방식만 바뀌므로 가용성과 성능에 영향이 없습니다.",
            odin_verdict_ko: "30일 이상 꾸준히 쓴 리소스를 기준으로 1년과 3년 약정을 비교한 뒤 재무 담당자의 승인을 받으세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "구독 · 상시 컴퓨트",
        },
        RuleMeta {
            id: "adv.cost.savings-plan",
            pillar: "cost",
            subcategory: "commitments",
            title_ko: "컴퓨팅 할인 약정(Savings Plan) 검토",
            title_en: "Consider a savings plan for compute",
            description_ko: "시간당 사용 금액을 약정하면 VM, Container Apps, AKS, Functions에 할인이 자동으로 적용됩니다.",
            benefits_ko: "VM 크기나 리전을 바꿔도 할인이 유지됩니다.",
            remediation_ko: "꾸준히 쓰는 시간당 금액에 맞춰 1년 또는 3년 약정을 검토하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/cost-management-billing/savings-plan/savings-plan-compute-overview",
            impact: "high",
            owner_agent: "Njord",
            action_type_ref: "tool.open-fix-pr",
            action_label_ko: "할인 약정 검토",
            automation_mode: "manual_guidance",
            risk_tier: "A3",
            downtime_class: "zero_downtime",
            waf_ref: "WAF CO:05 / FinOps",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["절감액은 아직 측정하지 않습니다. 실제 사용량과 계약 단가로 확인하세요."],
            reliability_tradeoff_ko: "결제 방식만 바뀌므로 가용성에 영향이 없습니다.",
            odin_verdict_ko: "컨테이너와 VM을 함께 쓰면 예약보다 유연합니다. 예약과 함께 비교하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "구독 · 컴퓨트 풀",
        },
        RuleMeta {
            id: "adv.cost.unattached-disks",
            pillar: "cost",
            subcategory: "orphan_cleanup",
            title_ko: "VM에 연결되지 않은 디스크 정리",
            title_en: "Clean up disks that no virtual machine uses",
            description_ko: "어느 VM에도 연결되지 않은 디스크에도 매달 비용이 나갑니다.",
            benefits_ko: "쓰지 않는 디스크 비용이 없어집니다. 스냅샷만 보관하면 비용이 크게 줄어듭니다.",
            remediation_ko: "중요한 데이터가 있는지 확인하고, 스냅샷을 만든 뒤 디스크를 정리하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-machines/disks-find-unattached-portal",
            impact: "medium",
            owner_agent: "Njord",
            action_type_ref: "remediate.remove-orphan-resource",
            action_label_ko: "백업한 뒤 남는 디스크 정리",
            automation_mode: "hil_guided_fix",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF CO:07 / FinOps",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["디스크의 하루 실제 비용이 있으면 그 금액으로 1년 절감액을 계산합니다."],
            reliability_tradeoff_ko: "스냅샷을 먼저 만들고 복원되는지 확인하면 데이터를 잃을 위험이 줄어듭니다.",
            odin_verdict_ko: "삭제하기 전에 담당자의 승인을 받으세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "관리 디스크",
        },
        RuleMeta {
            id: "adv.cost.unused-public-ip",
            pillar: "cost",
            subcategory: "orphan_cleanup",
            title_ko: "쓰지 않는 공용 IP 주소 해제",
            title_en: "Release public IP addresses that nothing uses",
            description_ko: "어디에도 연결되지 않은 공용 IP에 비용이 계속 나가고 있습니다.",
            benefits_ko: "쓰지 않는 IP 비용이 없어지고, 외부에서 공격받을 수 있는 지점도 줄어듭니다.",
            remediation_ko: "일부러 남겨 둔 IP가 아니라면 해제하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-network/ip-services/public-ip-addresses",
            impact: "low",
            owner_agent: "Njord",
            action_type_ref: "remediate.remove-orphan-resource",
            action_label_ko: "쓰지 않는 공용 IP 해제",
            automation_mode: "hil_guided_fix",
            risk_tier: "A1",
            downtime_class: "zero_downtime",
            waf_ref: "WAF CO:07 / FinOps",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["IP의 하루 실제 비용이 있으면 그 금액으로 1년 절감액을 계산합니다."],
            reliability_tradeoff_ko: "연결된 리소스가 없어 트래픽에 영향이 없습니다. DNS가 이 IP를 가리키는지만 먼저 확인하세요.",
            odin_verdict_ko: "DNS에서 쓰지 않는 것을 확인한 뒤 정리하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "공용 IP 주소",
        },
        RuleMeta {
            id: "adv.cost.llm-capacity-opt",
            pillar: "cost",
            subcategory: "ai_finops",
            title_ko: "AI 모델의 토큰 한도와 모델 선택 조정",
            title_en: "Adjust token limits and model choice of AI deployments",
            description_ko: "AI 모델에 할당한 분당 토큰 한도와 실제 사용량을 비교합니다. 간단한 작업은 더 작은 모델로 처리하면 비용이 줄어듭니다.",
            benefits_ko: "AI 토큰과 용량 비용, 불필요한 전력 사용을 줄입니다.",
            remediation_ko: "배포별 분당 토큰·요청 한도를 실제 최대 사용량에 맞추고, 규칙과 캐시로 먼저 처리하는 비율을 높이세요.",
            learn_more_url: "https://learn.microsoft.com/azure/ai-services/openai/how-to/provisioned-throughput-onboarding",
            impact: "medium",
            owner_agent: "Njord",
            action_type_ref: "ops.switch-t2-proposer-route",
            action_label_ko: "AI 모델 한도와 선택 조정",
            automation_mode: "shadow_simulation",
            risk_tier: "A1",
            downtime_class: "zero_downtime",
            waf_ref: "WAF CO:10 / AI FinOps",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["남는 토큰 한도를 줄이고 규칙으로 먼저 처리하면 AI 호출 비용이 줄어듭니다."],
            reliability_tradeoff_ko: "요청 제한 오류(429)가 나지 않도록 한도에 30% 여유를 두세요.",
            odin_verdict_ko: "답변 품질이 떨어지지 않는지 확인하면서 조금씩 조정하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "LLM 모델 배포",
        },
        // ── SECURITY (5) ──
        RuleMeta {
            id: "adv.sec.keyvault-hardening",
            pillar: "security",
            subcategory: "data_protection",
            title_ko: "Key Vault 영구 삭제 보호, RBAC 권한, 공용 접근 차단",
            title_en: "Protect Key Vault from purge, use RBAC and block public access",
            description_ko: "제거 보호가 꺼져 있거나 공용 네트워크를 허용한 Key Vault는 키가 영구 삭제되거나 외부에 노출될 수 있습니다.",
            benefits_ko: "비밀 값과 암호화 키의 영구 삭제를 막고, 허용된 사람과 네트워크만 접근하게 합니다.",
            remediation_ko: "제거 보호와 RBAC 권한 방식을 켜고, 공용 네트워크 접근을 끄세요.",
            learn_more_url: "https://learn.microsoft.com/azure/key-vault/general/security-features",
            impact: "high",
            owner_agent: "Forseti",
            action_type_ref: "remediate.enable-purge-protection",
            action_label_ko: "Key Vault 보호 설정 켜기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF SE:07 / MCSB DP-8",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["이 설정에는 추가 비용이 없습니다."],
            reliability_tradeoff_ko: "공용 접근을 끄기 전에 프라이빗 엔드포인트로 접속되는지 확인하세요.",
            odin_verdict_ko: "보안에 중요한 항목입니다. 프라이빗 엔드포인트가 있으면 바로 적용하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "Key Vault",
        },
        RuleMeta {
            id: "adv.sec.storage-public-tls",
            pillar: "security",
            subcategory: "network_and_encryption",
            title_ko: "스토리지의 공용 접근 차단과 HTTPS, TLS 1.2 적용",
            title_en: "Block public access to storage and require HTTPS with TLS 1.2",
            description_ko: "공용 접근, 익명 Blob 읽기, 오래된 TLS를 허용하면 데이터가 유출되거나 통신을 가로채일 수 있습니다.",
            benefits_ko: "통신이 암호화되고, 허용하지 않은 외부 접근을 막습니다.",
            remediation_ko: "익명 Blob 접근을 끄고, HTTPS 전용과 TLS 1.2 이상을 설정한 뒤 프라이빗 엔드포인트를 연결하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/storage/common/storage-security-guide",
            impact: "high",
            owner_agent: "Forseti",
            action_type_ref: "remediate.disable-public-access",
            action_label_ko: "스토리지 공용 접근 차단",
            automation_mode: "hil_guided_fix",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF SE:06 / MCSB NS-2",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["이 설정에는 추가 비용이 없습니다."],
            reliability_tradeoff_ko: "TLS 1.0/1.1을 쓰는 오래된 프로그램이 있는지 로그에서 먼저 확인하세요.",
            odin_verdict_ko: "영향받는 프로그램이 없으면 바로 적용하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "스토리지 계정",
        },
        RuleMeta {
            id: "adv.sec.vm-host-encryption-id",
            pillar: "security",
            subcategory: "identity_and_compute",
            title_ko: "가상 머신에 호스트 암호화와 관리 ID 적용",
            title_en: "Use encryption at host and a managed identity on virtual machines",
            description_ko: "호스트 암호화가 꺼져 있으면 임시 디스크와 캐시가 암호화되지 않습니다. 관리 ID가 없으면 VM에 비밀번호나 키를 저장하게 됩니다.",
            benefits_ko: "디스크 전체가 암호화되고, 비밀번호 없이 Azure에 인증할 수 있습니다.",
            remediation_ko: "VM에 관리 ID를 할당하고 호스트 암호화(encryptionAtHost)를 켜세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-machines/disks-enable-host-based-encryption-portal",
            impact: "high",
            owner_agent: "Forseti",
            action_type_ref: "remediate.assign-identity",
            action_label_ko: "호스트 암호화와 관리 ID 적용",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "restart_required",
            waf_ref: "WAF SE:05 / MCSB IM-1",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["관리 ID와 호스트 암호화에는 추가 비용이 없습니다."],
            reliability_tradeoff_ko: "호스트 암호화를 켤 때 VM을 잠시 멈춰야 합니다.",
            odin_verdict_ko: "저장된 비밀번호를 없애도록 관리 ID를 먼저 적용하고, 호스트 암호화는 변경 작업 시간에 적용하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "가상 머신",
        },
        RuleMeta {
            id: "adv.sec.acr-hardening",
            pillar: "security",
            subcategory: "supply_chain",
            title_ko: "컨테이너 레지스트리의 관리자 계정 끄기와 공용 접근 제한",
            title_en: "Turn off the admin user of container registries and restrict public access",
            description_ko: "공유 관리자 계정이나 공용 접근이 열려 있으면 컨테이너 이미지가 몰래 바뀔 위험이 커집니다.",
            benefits_ko: "허용된 계정만 이미지를 올리고 내려받을 수 있습니다.",
            remediation_ko: "관리자 계정을 끄고, 관리 ID에 이미지 내려받기(AcrPull) 권한을 준 뒤 프라이빗 엔드포인트를 연결하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/container-registry/container-registry-best-practices",
            impact: "medium",
            owner_agent: "Forseti",
            action_type_ref: "remediate.restrict-network-access",
            action_label_ko: "레지스트리 관리자 계정 끄기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF SE:11 / MCSB IM-3",
            cost_implication_tier: "low",
            cost_factors: &["프라이빗 엔드포인트를 쓰려면 Premium 등급이 필요합니다."],
            reliability_tradeoff_ko: "CI/CD가 관리자 키 대신 OIDC나 관리 ID로 로그인하는지 먼저 확인하세요.",
            odin_verdict_ko: "CI/CD 로그인 방식을 바꾼 뒤 관리자 계정을 끄세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "컨테이너 레지스트리",
        },
        RuleMeta {
            id: "adv.sec.subnet-nsg",
            pillar: "security",
            subcategory: "network_and_encryption",
            title_ko: "서브넷에 네트워크 보안 그룹(NSG) 연결",
            title_en: "Associate a network security group with every subnet",
            description_ko: "NSG가 없는 서브넷은 포트 접근을 막을 규칙이 없어, 침입한 공격자가 내부로 퍼지기 쉽습니다.",
            benefits_ko: "서브넷마다 허용할 트래픽을 정하고 기록할 수 있습니다.",
            remediation_ko: "워크로드 서브넷에 NSG를 연결하고, 필요한 트래픽만 허용하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-network/network-security-groups-overview",
            impact: "medium",
            owner_agent: "Forseti",
            action_type_ref: "remediate.restrict-network-access",
            action_label_ko: "서브넷에 NSG 연결",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF SE:06 / MCSB NS-1",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["NSG에는 추가 비용이 없습니다."],
            reliability_tradeoff_ko: "허용할 트래픽 목록을 먼저 확인하면 서비스가 멈추지 않습니다.",
            odin_verdict_ko: "비용이 들지 않는 필수 보안 설정입니다. 프라이빗 엔드포인트·게이트웨이 전용 서브넷은 제외하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "가상 네트워크 서브넷",
        },
        RuleMeta {
            id: "adv.sec.ai-cognitive-hardening",
            pillar: "security",
            subcategory: "ai_and_identity_governance",
            title_ko: "AI 서비스의 API 키 로그인과 공용 접근 끄기, 진단 로그 켜기",
            title_en: "Turn off API keys and public access of AI services and turn on diagnostic logs",
            description_ko: "API 키 로그인이나 공용 네트워크를 허용하거나 진단 로그가 없는 AI 리소스는 도용돼도 알아차리기 어렵습니다.",
            benefits_ko: "Entra ID로만 로그인하고 사설망에서만 접근하며, 사용 기록이 남습니다.",
            remediation_ko: "API 키 로그인과 공용 네트워크 접근을 끄고 진단 로그를 켜세요. 기준에 맞지 않는 리소스는 격리하고 백업한 뒤 승인을 받아 삭제하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/ai-services/security-controls-policy",
            impact: "high",
            owner_agent: "Valkyrie",
            action_type_ref: "remediate.azure-policy-managed",
            action_label_ko: "AI 서비스 접근 제한과 로그 켜기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "low_risk_network_cutover",
            waf_ref: "WAF SE:05 / MCSB IM-1 · NS-2 · LT-3",
            cost_implication_tier: "low_cost_impact",
            cost_factors: &["프라이빗 엔드포인트와 로그 저장에 적은 요금이 나옵니다."],
            reliability_tradeoff_ko: "관리 ID에 권한을 먼저 준 뒤 API 키를 끄면 서비스가 멈추지 않습니다.",
            odin_verdict_ko: "AI 계정 도용을 막는 필수 설정입니다. 6가지 Azure Policy를 감사에서 차단으로 바꾸고, 기존 리소스도 함께 격리하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "Azure OpenAI · Cognitive Services",
        },
        // ── OPERATIONAL EXCELLENCE (4) ──
        RuleMeta {
            id: "adv.oe.mandatory-tags",
            pillar: "operational_excellence",
            subcategory: "governance_and_tagging",
            title_ko: "환경과 업무 태그가 없는 리소스에 태그 붙이기",
            title_en: "Add the missing environment and workload tags",
            description_ko: "환경과 워크로드 태그가 없으면 비용을 나누거나 담당자를 찾거나 환경별 안전 정책을 적용할 수 없습니다.",
            benefits_ko: "비용을 담당 업무별로 정확히 나누고, 장애가 나면 담당자를 바로 찾을 수 있습니다.",
            remediation_ko: "리소스 그룹과 배포 템플릿에 fdai:env, fdai:workload, owner 태그를 붙이세요.",
            learn_more_url: "https://learn.microsoft.com/azure/cloud-adoption-framework/ready/azure-best-practices/resource-tagging",
            impact: "medium",
            owner_agent: "Mimir",
            action_type_ref: "remediate.tag-add",
            action_label_ko: "빠진 태그 붙이기",
            automation_mode: "hil_guided_fix",
            risk_tier: "A0",
            downtime_class: "zero_downtime",
            waf_ref: "WAF OE:04 / CAF Governance",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["태그에는 비용이 들지 않습니다."],
            reliability_tradeoff_ko: "태그 정보만 바꾸므로 서비스가 멈추지 않습니다.",
            odin_verdict_ko: "서비스에 영향을 주지 않는 작업이라 한꺼번에 처리하기 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "핵심 Azure 리소스",
        },
        RuleMeta {
            id: "adv.oe.cae-app-insights",
            pillar: "operational_excellence",
            subcategory: "observability",
            title_ko: "Container Apps에 Application Insights 연결",
            title_en: "Connect Application Insights to Container Apps",
            description_ko: "Application Insights가 연결되지 않아 요청이 어디서 느려지거나 실패하는지 추적할 수 없습니다.",
            benefits_ko: "장애 원인을 더 빨리 찾고, 요청 지연과 오류율을 바로 볼 수 있습니다.",
            remediation_ko: "Container Apps 환경에 Application Insights를 연결하고 OpenTelemetry 내보내기를 켜세요.",
            learn_more_url: "https://learn.microsoft.com/azure/container-apps/observability",
            impact: "medium",
            owner_agent: "Heimdall",
            action_type_ref: "remediate.enable-diagnostic-settings",
            action_label_ko: "Application Insights 연결",
            automation_mode: "fix_pr",
            risk_tier: "A1",
            downtime_class: "zero_downtime",
            waf_ref: "WAF OE:07 / Observability",
            cost_implication_tier: "low",
            cost_factors: &["수집한 양(GB)만큼 요금이 나옵니다."],
            reliability_tradeoff_ko: "장애를 복구하는 시간이 줄어듭니다.",
            odin_verdict_ko: "일부 요청만 수집하도록 비율을 정하면 비용을 줄일 수 있습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "Container Apps 환경",
        },
        RuleMeta {
            id: "adv.oe.alert-coverage",
            pillar: "operational_excellence",
            subcategory: "monitoring_and_alerts",
            title_ko: "주요 리소스 그룹에 장애 알림과 받는 사람 정하기",
            title_en: "Set outage alerts and their recipients for the main resource groups",
            description_ko: "알림 규칙이나 받는 사람이 없으면 리전 장애, 할당 실패, 성능 저하를 뒤늦게 알게 됩니다.",
            benefits_ko: "장애를 더 빨리 발견하고 담당자에게 바로 알립니다.",
            remediation_ko: "주요 리소스 그룹마다 Service Health와 지표 이상 알림 규칙을 만들고, 알림을 받을 담당자(Action Group)를 연결하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/service-health/alerts-activity-log-service-notifications-portal",
            impact: "medium",
            owner_agent: "Heimdall",
            action_type_ref: "ops.update-alert-routing",
            action_label_ko: "장애 알림과 받는 사람 정하기",
            automation_mode: "hil_guided_fix",
            risk_tier: "A1",
            downtime_class: "zero_downtime",
            waf_ref: "WAF OE:07 / SRE Alerting",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["Service Health 알림은 무료입니다."],
            reliability_tradeoff_ko: "불필요한 알림이 늘지 않도록 알림 품질 기준과 함께 설정하세요.",
            odin_verdict_ko: "비용이 들지 않고 서비스도 멈추지 않으니 꼭 적용하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "리소스 그룹",
        },
        RuleMeta {
            id: "adv.oe.log-retention-auth",
            pillar: "operational_excellence",
            subcategory: "observability",
            title_ko: "로그를 90일 이상 보관하고 공유 키 로그인 끄기",
            title_en: "Keep logs for 90 days or more and turn off shared key sign-in",
            description_ko: "로그를 30일만 보관하거나 공유 키 로그인을 허용하면, 지난 장애를 조사하기 어렵고 보안 기준에도 맞지 않습니다.",
            benefits_ko: "감사에 필요한 기록이 남고, 공유 키가 유출될 위험이 없어집니다.",
            remediation_ko: "주요 작업 영역의 보존 기간을 90일 이상으로 늘리고 공유 키 로그인을 끄세요.",
            learn_more_url: "https://learn.microsoft.com/azure/azure-monitor/logs/data-retention-configure",
            impact: "low",
            owner_agent: "Saga",
            action_type_ref: "remediate.set-retention-policy",
            action_label_ko: "로그 보존 기간 늘리기",
            automation_mode: "fix_pr",
            risk_tier: "A1",
            downtime_class: "zero_downtime",
            waf_ref: "WAF OE:07 / Audit",
            cost_implication_tier: "low",
            cost_factors: &["31일보다 오래 보관하는 로그에 적은 요금이 나옵니다."],
            reliability_tradeoff_ko: "공유 키를 끄기 전에 로그 수집 프로그램이 Entra ID로 로그인하는지 확인하세요.",
            odin_verdict_ko: "운영·감사용 작업 영역부터 적용하세요. 임시 실험용은 30일로 두어도 됩니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "Log Analytics 작업 영역",
        },
        // ── PERFORMANCE (4) ──
        RuleMeta {
            id: "adv.perf.nic-accelerated-net",
            pillar: "performance",
            subcategory: "networking",
            title_ko: "가상 머신의 가속 네트워킹 켜기",
            title_en: "Turn on accelerated networking for virtual machines",
            description_ko: "가속 네트워킹이 꺼진 VM은 통신이 느려지고 CPU를 더 씁니다.",
            benefits_ko: "추가 비용 없이 네트워크가 빨라집니다.",
            remediation_ko: "지원하는 크기의 VM에서 가속 네트워킹(Accelerated Networking)을 켜세요.",
            learn_more_url: "https://learn.microsoft.com/azure/virtual-network/accelerated-networking-overview",
            impact: "medium",
            owner_agent: "Freyr",
            action_type_ref: "remediate.right-size",
            action_label_ko: "가속 네트워킹 켜기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "restart_required",
            waf_ref: "WAF PE:07 / Compute Network",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["가속 네트워킹에는 추가 비용이 없습니다."],
            reliability_tradeoff_ko: "실행 중인 VM은 잠시 멈추거나 재시작해야 합니다.",
            odin_verdict_ko: "비용이 들지 않으니 다음 정기 점검 때 한꺼번에 적용하는 것이 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "네트워크 인터페이스",
        },
        RuleMeta {
            id: "adv.perf.acr-sku-retention",
            pillar: "performance",
            subcategory: "storage_and_registry",
            title_ko: "컨테이너 레지스트리 등급 올리기와 오래된 이미지 정리",
            title_en: "Raise the tier of container registries and clean up old images",
            description_ko: "Basic 등급 레지스트리는 동시에 내려받을 수 있는 이미지 수가 적어, AKS 확장이나 동시 빌드 때 배포가 늦어질 수 있습니다.",
            benefits_ko: "이미지를 더 빨리 내려받고, 태그 없는 이미지를 자동으로 정리합니다.",
            remediation_ko: "운영·CI용 레지스트리를 Standard 또는 Premium으로 올리고 이미지 보존 정책을 켜세요.",
            learn_more_url: "https://learn.microsoft.com/azure/container-registry/container-registry-skus",
            impact: "medium",
            owner_agent: "Freyr",
            action_type_ref: "remediate.right-size",
            action_label_ko: "레지스트리 등급과 보존 정책 조정",
            automation_mode: "fix_pr",
            risk_tier: "A1",
            downtime_class: "zero_downtime",
            waf_ref: "WAF PE:05 / Container",
            cost_implication_tier: "low",
            cost_factors: &["Basic에서 Standard로 올리면 한 달에 약 $15가 더 나옵니다."],
            reliability_tradeoff_ko: "서비스를 멈추지 않고 등급을 바꿀 수 있습니다.",
            odin_verdict_ko: "배포가 자주 늦어지는 레지스트리부터 적용하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "컨테이너 레지스트리",
        },
        RuleMeta {
            id: "adv.perf.aks-nodepool-scale",
            pillar: "performance",
            subcategory: "autoscaling",
            title_ko: "AKS 노드 수가 사용량에 맞춰 바뀌게 하기",
            title_en: "Let AKS change the number of nodes with the load",
            description_ko: "노드 수가 고정돼 있으면 사용량이 늘 때 파드가 대기하고, 줄 때는 노드가 남습니다.",
            benefits_ko: "사용량에 맞춰 노드 수가 바뀌어 응답 속도가 안정됩니다.",
            remediation_ko: "노드 풀의 자동 확장을 켜고, 사용량에 맞는 최소·최대 노드 수를 정하세요.",
            learn_more_url: "https://learn.microsoft.com/azure/aks/cluster-autoscaler",
            impact: "medium",
            owner_agent: "Freyr",
            action_type_ref: "ops.scale-out",
            action_label_ko: "노드 자동 확장 켜기",
            automation_mode: "fix_pr",
            risk_tier: "A2",
            downtime_class: "zero_downtime",
            waf_ref: "WAF PE:05 / Autoscaling",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["한가할 때 노드가 줄어 비용도 함께 줄어듭니다."],
            reliability_tradeoff_ko: "파드가 기다리는 시간과 남는 노드 비용이 함께 줄어듭니다.",
            odin_verdict_ko: "성능과 비용이 함께 좋아집니다. 예측한 사용량에 맞춰 최소·최대 노드 수를 정하세요.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "AKS 노드풀",
        },
        RuleMeta {
            id: "adv.perf.lb-health-probes",
            pillar: "performance",
            subcategory: "networking",
            title_ko: "Load Balancer가 멈춘 서버를 제외하도록 상태 확인 켜기",
            title_en: "Add health probes so the load balancer skips failed servers",
            description_ko: "상태 확인이 없는 Load Balancer는 느리거나 멈춘 서버에도 계속 요청을 보냅니다.",
            benefits_ko: "비정상 서버를 몇 초 안에 제외해 응답 속도가 고르게 유지됩니다.",
            remediation_ko: "Load Balancer 규칙에 상태 확인을 연결하세요. 권장값은 5초 간격, 2회 실패입니다.",
            learn_more_url: "https://learn.microsoft.com/azure/load-balancer/load-balancer-custom-probe-overview",
            impact: "low",
            owner_agent: "Freyr",
            action_type_ref: "remediate.apply-preflight-toggle",
            action_label_ko: "상태 확인 켜기",
            automation_mode: "fix_pr",
            risk_tier: "A1",
            downtime_class: "zero_downtime",
            waf_ref: "WAF PE:07 / Load Balancing",
            cost_implication_tier: "no_cost_impact",
            cost_factors: &["상태 확인에는 추가 비용이 없습니다."],
            reliability_tradeoff_ko: "응답 속도와 가용성이 함께 좋아집니다.",
            odin_verdict_ko: "비용이 들지 않고 서비스도 멈추지 않으니 바로 적용하는 것이 좋습니다.",
            retirement_date: None,
            retirement_days_left: None,
            replacement_target: None,
            target_resource_label_ko: "로드 밸런서",
        },
    ];
    static ALL_RULES: OnceLock<Vec<RuleMeta>> = OnceLock::new();
    ALL_RULES
        .get_or_init(|| {
            let mut combined = Vec::with_capacity(
                RULES.len() + super::part3_extended_security_rules::EXTENDED_SECURITY_RULES.len(),
            );
            combined.extend_from_slice(RULES);
            combined.extend_from_slice(super::part3_extended_security_rules::EXTENDED_SECURITY_RULES);
            combined
        })
        .as_slice()
}

pub(super) fn extract_rg(resource_id: &str, parent_id: &str) -> String {
    for src in [resource_id, parent_id] {
        let lower = src.to_ascii_lowercase();
        for marker in ["/resource-group/", "/resourcegroups/"] {
            if let Some(pos) = lower.find(marker) {
                let rest = &src[pos + marker.len()..];
                let rg = rest.split('/').next().unwrap_or("").trim();
                if !rg.is_empty() {
                    return rg.to_string();
                }
            }
        }
    }
    "subscription-scope".to_string()
}

pub(super) fn extract_env(tags: &Value, rg: &str, name: &str) -> String {
    for k in ["fdai:env", "env", "environment", "Environment"] {
        if let Some(v) = tags.get(k).and_then(Value::as_str) {
            let clean = v.trim().to_ascii_lowercase();
            if !clean.is_empty() {
                return clean;
            }
        }
    }
    let combined = format!("{rg} {name}").to_ascii_lowercase();
    if combined.contains("prod") || combined.contains("release") {
        "prod".to_string()
    } else if combined.contains("lab") || combined.contains("demo") || combined.contains("test") {
        "lab".to_string()
    } else if combined.contains("dev") || combined.contains("ci") {
        "dev".to_string()
    } else {
        "unspecified".to_string()
    }
}

pub(super) fn extract_workload(tags: &Value, rg: &str) -> String {
    for k in ["fdai:workload", "workload", "fdai:layer", "fdai:purpose"] {
        if let Some(v) = tags.get(k).and_then(Value::as_str) {
            let clean = v.trim();
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
    }
    rg.to_string()
}

pub(super) fn detect_cluster_key(name: &str) -> Option<String> {
    let low = name.to_ascii_lowercase();
    if low.starts_with("fdai-ci-worker-docker-") {
        return Some("fdai-ci-worker-docker-* (탄력 CI 워커 풀)".to_string());
    }
    if low.starts_with("vm-runner-") {
        return Some("vm-runner-* (빌드/검증 러너 풀)".to_string());
    }
    if low.starts_with("aks-") && low.contains("-vmss") {
        return Some("aks-*-vmss (AKS 노드 확장 집합)".to_string());
    }
    None
}

pub(super) fn parse_zones(doc: &Value, props: &Value) -> Vec<String> {
    for candidate in [
        doc.get("zones"),
        props.get("zones"),
        props.get("availabilityZones"),
    ] {
        if let Some(arr) = candidate.and_then(Value::as_array) {
            let z: Vec<String> = arr
                .iter()
                .filter_map(|v| {
                    v.as_str()
                        .map(|s| s.to_string())
                        .or_else(|| v.as_i64().map(|n| n.to_string()))
                })
                .collect();
            if !z.is_empty() {
                return z;
            }
        }
    }
    Vec::new()
}

pub(super) fn impact_weight(impact: &str) -> f64 {
    match impact {
        "high" => 3.0,
        "medium" => 2.0,
        _ => 1.0,
    }
}

pub(super) fn check_disk_vm_zone_alignment(
    disk: &LiveResource,
    neighbors_map: &HashMap<String, Vec<Value>>,
    res_index: &HashMap<&str, &LiveResource>,
) -> (bool, Value) {
    let sku_up = disk.sku_name.to_ascii_uppercase();
    let is_zrs = sku_up.contains("ZRS");
    let mut attached_vm_id: Option<String> = None;
    let mut attached_vm_zones: Vec<String> = Vec::new();
    if let Some(links) = neighbors_map.get(&disk.resource_id) {
        for lk in links {
            if let Some(tid) = lk.get("target").and_then(Value::as_str) {
                if let Some(vm) = res_index.get(tid) {
                    if vm.resource_type == "compute.vm" {
                        attached_vm_id = Some(vm.name.clone());
                        attached_vm_zones = vm.zones.clone();
                        break;
                    }
                }
            }
        }
    }
    let aligned = if is_zrs {
        true
    } else if !attached_vm_zones.is_empty() {
        !disk.zones.is_empty() && disk.zones.iter().any(|z| attached_vm_zones.contains(z))
    } else {
        !disk.zones.is_empty()
    };
    (
        aligned,
        json!({
            "sku": disk.sku_name,
            "disk_zones": disk.zones,
            "attached_vm": attached_vm_id.unwrap_or_else(|| "none_linked".to_string()),
            "attached_vm_zones": attached_vm_zones,
            "zrs_redundant": is_zrs,
            "disk_size_gb": disk.props.get("diskSizeGB").and_then(Value::as_i64).unwrap_or(0),
            "disk_state": disk.props.get("diskState").and_then(Value::as_str).unwrap_or(&disk.status),
            "expected": "disk zones match linked VM zone via ontology_link or ZRS SKU"
        }),
    )
}
