// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Zero-I/O Causal Reasoning & Legitimate-Backup Confounder Control
//! for Azure VM Managed Disk, Disk Snapshot, VM Image, and Compute Gallery Code/Data Exfiltration
//! (`DISK-SNAP-03`, `DS-RT-01, 05, 06, 08, 12, 14, 19, 21`, `PII-EXF-06`, `PII-EXF-57..60`).
//!
//! Distinguishes malicious offline code/secret theft chains:
//! - Chain A (`ActiveSasExportChain`): `snapshots/write` -> `beginGetAccess/action` SAS URL export (including cross-resource actor correlation)
//! - Chain B (`CrossVmOfflineMountChain`): VM image / Compute Gallery share or `virtualMachines/capture`
//! - Chain C (`RbacToSnapshotEscalationChain`): scoped `roleAssignments/write` followed within 3,600s by `snapshots/write`
//! - Chain D (`PublicOrUnauthDiskExposure`): `networkAccessPolicy=AllowAll`/omitted, `dataAccessAuthMode!=AzureActiveDirectory`,
//!   cross-subscription `sourceResourceId`, or orphaned `Unattached` disk exposure
//! - Mass Snapshot Burst (`>= 5` snapshots by one actor within 10 minutes invalidates backup confounder suppression)
//! from benign Azure Backup / Site Recovery snapshots (exact Microsoft 1st-party service principal allowlist,
//! rejecting `@` UPN spoofing and unobserved nodes via fail-closed lookup).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::higher_order_monitor::{compute_hot_canonical_digest_hex, round4};
use fdai_contracts::azure_resource_hot_causal::{
    AzurePiiExfiltrationFindingContract, AzureReadOnlyProbeKind, AzureReadOnlyProbePlanContract,
};
use fdai_contracts::subscription_security::{
    ActivitySignalKind, SecurityNode, SecurityNodeKind, SubscriptionSecuritySnapshot,
};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum temporal window (1 hour) linking an RBAC escalation or snapshot creation to a subsequent export.
pub const MAX_RBAC_TO_SNAPSHOT_CAUSAL_WINDOW_MS: i64 = 3_600_000;
/// Mass disk snapshot harvesting burst threshold (`DS-RT-14`): >= 5 snapshots in 10 minutes invalidates backup suppression.
pub const MASS_SNAPSHOT_BURST_THRESHOLD: usize = 5;
pub const MASS_SNAPSHOT_BURST_WINDOW_MS: i64 = 600_000;
/// Hard upper bound on disk/snapshot findings emitted per evaluation (`DS-RT-21`).
pub const MAX_DISK_SNAPSHOT_FINDINGS: usize = 64;

/// Sanitizes target ARM resource IDs from untrusted Activity Log / Event Grid events (`DS-RT-19`).
#[must_use]
pub fn sanitize_disk_target_id(raw: &str) -> Option<&str> {
    let t = raw.trim();
    if t.is_empty()
        || t.len() > 512
        || t.contains("::")
        || t.chars().any(char::is_control)
    {
        return None;
    }
    Some(t)
}

/// Returns `true` ONLY for exact Microsoft first-party backup/DR service principal identifiers (`DS-RT-01`).
/// Rejects any UPN containing `@` (e.g., `evil-backupmanagementservice@attacker.invalid`) and forbids
/// substring/prefix matching so attackers can never spoof a trusted backup actor.
#[must_use]
pub fn is_trusted_azure_backup_actor(actor_id: &str) -> bool {
    let low = actor_id.trim().to_ascii_lowercase();
    if low.is_empty() || low.contains('@') || low.len() > 128 {
        return false;
    }
    matches!(
        low.as_str(),
        "azurebackup"
            | "backupmanagementservice"
            | "microsoft.recoveryservices"
            | "microsoft.dataprotection"
            | "azuresiterecovery"
            | "asr-service"
    )
}

fn extract_arm_resource_group_lower(arm_id: &str) -> Option<String> {
    let low = arm_id.trim().to_ascii_lowercase();
    let after = low.split_once("/resourcegroups/")?.1;
    let rg = after.split('/').next().unwrap_or("").trim();
    if rg.is_empty() {
        None
    } else {
        Some(rg.to_string())
    }
}

/// Evaluates all malicious VM Disk/Snapshot/Image/Gallery code & data exfiltration causal chains
/// plus fail-closed legitimate Azure Backup confounder blocking (`DISK-SNAP-03`, `DS-RT-01..21`).
///
/// Returns `(findings, extra_readonly_probe_plans)` with `execution_authority = false` and `read_only_guaranteed = true`.
#[must_use]
pub fn evaluate_disk_snapshot_causal_exfil_chains(
    snapshot: &SubscriptionSecuritySnapshot,
    guard_map: &BTreeMap<String, Option<bool>>,
    existing_probe_ids: &mut BTreeSet<String>,
) -> (
    Vec<AzurePiiExfiltrationFindingContract>,
    Vec<AzureReadOnlyProbePlanContract>,
) {
    let mut findings = Vec::new();
    let mut extra_probes = Vec::new();

    // Case-insensitive ARM Resource ID index (`DS-RT-05`)
    let node_by_id_lower: BTreeMap<String, &SecurityNode> = snapshot
        .nodes
        .iter()
        .map(|n| (n.node_id.trim().to_ascii_lowercase(), n))
        .collect();

    let rbac_events: Vec<_> = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::RbacEscalation)
        .collect();
    let snap_created: Vec<_> = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::DiskSnapshotCreated)
        .collect();
    let sas_exports: Vec<_> = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::DiskSnapshotSasExported)
        .collect();
    let image_exports: Vec<_> = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::DiskImageOrGalleryExported)
        .collect();

    // Composite deduplication key `(target_lower, pattern_id)` so multi-stage attacks on one resource never shadow each other (`DS-RT-12`)
    let mut emitted_keys: BTreeSet<(String, &'static str)> = BTreeSet::new();

    let mut emit_probe = |target_id: &str, hypothesis_id: &str, reason_ko: String| {
        let Some(clean_target) = sanitize_disk_target_id(target_id) else {
            return;
        };
        let probe_id = format!(
            "probe-disksnap-{}",
            &compute_hot_canonical_digest_hex(&[
                ("sub", &snapshot.subscription_id),
                ("target", clean_target),
                ("kind", AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary.slug()),
            ])[..12]
        );
        if existing_probe_ids.insert(probe_id.clone()) {
            extra_probes.push(AzureReadOnlyProbePlanContract {
                probe_id,
                hypothesis_id: hypothesis_id.to_string(),
                target_resource_id: clean_target.to_string(),
                target_resource_kind: String::from("managed_disk_or_snapshot"),
                probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
                guard_predicate: String::from("compute_disk_snapshot_locked"),
                expected_evidence_signal: String::from(
                    "networkAccessPolicy=DenyAll|AllowPrivate(same-sub diskAccessId), dataAccessAuthMode=AzureActiveDirectory, diskState!=ActiveSAS",
                ),
                reason_ko,
                read_only_guaranteed: true,
                execution_authority: false,
            });
        }
    };

    // === Chain A: Active SAS URL export (`beginGetAccess/action`) — ALWAYS CRITICAL ===
    for sig in &sas_exports {
        let Some(target) = sanitize_disk_target_id(&sig.target_node_id) else {
            continue;
        };
        let tlow = target.to_ascii_lowercase();
        if !emitted_keys.insert((tlow.clone(), "PII-EXF-06")) {
            continue;
        }
        // Cross-resource actor temporal correlation (`DS-RT-08`): same actor created ANY snapshot/disk within 1h
        let actor_created_recently = snap_created.iter().any(|c| {
            let dt = sig.event_time_ms.saturating_sub(c.event_time_ms);
            (0..=MAX_RBAC_TO_SNAPSHOT_CAUSAL_WINDOW_MS).contains(&dt)
                && (c.actor_id.eq_ignore_ascii_case(&sig.actor_id)
                    || c.target_node_id.trim().to_ascii_lowercase() == tlow)
        });
        let finding_id = format!(
            "disk-exfil-sas-{}",
            &compute_hot_canonical_digest_hex(&[
                ("sub", &snapshot.subscription_id),
                ("sig", &sig.signal_id),
                ("target", target),
            ])[..12]
        );
        let title_ko = if actor_created_recently {
            String::from("VM 디스크 스냅샷 생성 직후 beginGetAccess SAS URL 외부 반출 연쇄 확정")
        } else {
            String::from("Azure Managed Disk·Snapshot beginGetAccess SAS URL 외부 다운로드 링크 발급 탐지")
        };
        let reason_ko = format!(
            "행위자 `{}`가 리소스 `{target}`에 대해 `beginGetAccess/action` SAS URL 발급을 시도했습니다({}). VM OS/데이터 디스크의 소스코드·시크릿·PII가 오프라인으로 외부 유출될 수 있으며, 백업 주체 예외 없이 즉시 차단·조사해야 합니다.",
            sig.actor_id,
            if actor_created_recently {
                "스냅샷/디스크 생성 -> SAS 발급 교차 리소스 시계열 연쇄 확인"
            } else {
                "직접 디스크/스냅샷 SAS 발급 또는 정찰 시도"
            }
        );
        emit_probe(target, &finding_id, reason_ko.clone());
        findings.push(AzurePiiExfiltrationFindingContract {
            finding_id,
            pattern_id: String::from("PII-EXF-06"),
            pattern_domain: String::from("storage_sas_snapshot"),
            mitre_technique: String::from("T1537"),
            source_pii_resource_id: target.to_string(),
            conduit_resource_id: format!("actor:{}", sig.actor_id),
            egress_sink_kind: String::from("disk_snapshot_sas_export"),
            guard_predicate: format!("{target}::compute_disk_snapshot_locked"),
            probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
            causal_grade: String::from("directly_observed"),
            tot_triggered: false,
            confounder_blocked: false,
            risk_score: if actor_created_recently { 0.99 } else { 0.96 },
            summary_ko: format!("[{title_ko}] {reason_ko}"),
            execution_authority: false,
            requires_hil_approval: true,
        });
    }

    // === Chain B: VM Image / Compute Gallery / VM Capture exfiltration ===
    for sig in &image_exports {
        let Some(target) = sanitize_disk_target_id(&sig.target_node_id) else {
            continue;
        };
        let tlow = target.to_ascii_lowercase();
        if !emitted_keys.insert((tlow.clone(), "PII-EXF-59")) {
            continue;
        }
        let actor_created_recently = snap_created.iter().any(|c| {
            let dt = sig.event_time_ms.saturating_sub(c.event_time_ms);
            (0..=MAX_RBAC_TO_SNAPSHOT_CAUSAL_WINDOW_MS).contains(&dt)
                && c.actor_id.eq_ignore_ascii_case(&sig.actor_id)
        });
        let finding_id = format!(
            "disk-exfil-img-{}",
            &compute_hot_canonical_digest_hex(&[
                ("sub", &snapshot.subscription_id),
                ("sig", &sig.signal_id),
                ("target", target),
            ])[..12]
        );
        let reason_ko = format!(
            "행위자 `{}`가 VM 디스크 이미지 생성·캡처 또는 Compute Gallery 공유(`{}`)를 수행했습니다{}. 코드·기밀이 포함된 VM 이미지를 외부 구독/테넌트로 복제 반출하는 경로입니다.",
            sig.actor_id,
            sig.detail,
            if actor_created_recently { " (동일 행위자 스냅샷 생성 연쇄 포함)" } else { "" }
        );
        emit_probe(target, &finding_id, reason_ko.clone());
        findings.push(AzurePiiExfiltrationFindingContract {
            finding_id,
            pattern_id: String::from("PII-EXF-59"),
            pattern_domain: String::from("storage_sas_snapshot"),
            mitre_technique: String::from("T1537"),
            source_pii_resource_id: target.to_string(),
            conduit_resource_id: format!("actor:{}", sig.actor_id),
            egress_sink_kind: String::from("compute_gallery_image_share"),
            guard_predicate: format!("{target}::compute_disk_snapshot_locked"),
            probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
            causal_grade: String::from("directly_observed"),
            tot_triggered: false,
            confounder_blocked: false,
            risk_score: if actor_created_recently { 0.97 } else { 0.94 },
            summary_ko: format!(
                "[VM 디스크 이미지화 및 Azure Compute Gallery 교차 테넌트/외부 공유 유출 탐지] {reason_ko}"
            ),
            execution_authority: false,
            requires_hil_approval: true,
        });
    }

    // === Chain C & Legitimate Backup Confounder Control for `DiskSnapshotCreated` ===
    for sig in &snap_created {
        let Some(target) = sanitize_disk_target_id(&sig.target_node_id) else {
            continue;
        };
        let tlow = target.to_ascii_lowercase();
        let node = node_by_id_lower.get(&tlow).copied();
        // Fail-closed (`DS-RT-05`): an unobserved node (`node.is_none()`) is NEVER suppressed as benign backup!
        let node_exposed = node.is_none()
            || node.is_some_and(|n| {
                n.public_network_access_enabled
                    || n.is_internet_exposed
                    || n.local_auth_enabled
                    || n.tags
                        .get("cross_subscription_source")
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
            });
        let detail_low = sig.detail.to_ascii_lowercase();
        let cross_vm_or_copy = detail_low.contains("other-vm")
            || detail_low.contains("cross-rg")
            || detail_low.contains("cross-sub")
            || detail_low.contains("attach")
            || detail_low.contains("disks/write")
            || detail_low.contains("diskaccesses/write")
            || detail_low.contains("restorepoints/write")
            || detail_low.contains("allowall");
        let target_rg = extract_arm_resource_group_lower(&tlow);
        // Scoped RBAC->Snapshot causal link (`DS-RT-06`): same actor, same target, OR privileged
        // disk/snapshot/contributor/owner escalation scoped to the same RG or subscription root
        // (never lets an unrelated dev RG Contributor grant contaminate scheduled prod AzureBackup).
        let preceded_by_rbac = rbac_events.iter().any(|r| {
            let dt = sig.event_time_ms.saturating_sub(r.event_time_ms);
            let r_detail = r.detail.to_ascii_lowercase();
            let r_target = r.target_node_id.trim().to_ascii_lowercase();
            let r_rg = extract_arm_resource_group_lower(&r_target);
            let scope_overlaps = match (&target_rg, &r_rg) {
                (Some(trg), Some(rrg)) => trg == rrg,
                _ => true,
            };
            let privileged_role_change = r_detail.contains("snapshot")
                || r_detail.contains("disk")
                || r_detail.contains("contributor")
                || r_detail.contains("owner");
            (0..=MAX_RBAC_TO_SNAPSHOT_CAUSAL_WINDOW_MS).contains(&dt)
                && (r.actor_id.eq_ignore_ascii_case(&sig.actor_id)
                    || (!r_target.is_empty() && r_target == tlow)
                    || (scope_overlaps && privileged_role_change))
        });
        let has_any_sas_for_actor = sas_exports.iter().any(|x| {
            x.actor_id.eq_ignore_ascii_case(&sig.actor_id)
                || x.target_node_id.trim().to_ascii_lowercase() == tlow
        });
        // Mass Snapshot Harvesting burst detection (`DS-RT-14`): >= 5 snapshots by same actor within 10 minutes
        let burst_count = snap_created
            .iter()
            .filter(|other| {
                other.actor_id.eq_ignore_ascii_case(&sig.actor_id)
                    && (sig.event_time_ms.saturating_sub(other.event_time_ms)).abs()
                        <= MASS_SNAPSHOT_BURST_WINDOW_MS
            })
            .count();
        let mass_snapshot_burst = burst_count >= MASS_SNAPSHOT_BURST_THRESHOLD;

        // Confounder control: ONLY exact trusted 1st-party backup actor + observed locked node + zero escalation/burst/SAS
        let is_benign_backup_confounder = is_trusted_azure_backup_actor(&sig.actor_id)
            && node.is_some()
            && !node_exposed
            && !cross_vm_or_copy
            && !preceded_by_rbac
            && !has_any_sas_for_actor
            && !mass_snapshot_burst;

        let pattern_id: &'static str = if is_benign_backup_confounder {
            "PII-EXF-57"
        } else if preceded_by_rbac || mass_snapshot_burst {
            "PII-EXF-60"
        } else {
            "PII-EXF-57"
        };
        if !emitted_keys.insert((tlow.clone(), pattern_id)) {
            continue;
        }
        let finding_id = format!(
            "disk-exfil-snap-{}",
            &compute_hot_canonical_digest_hex(&[
                ("sub", &snapshot.subscription_id),
                ("sig", &sig.signal_id),
                ("target", target),
            ])[..12]
        );
        let (title_ko, risk_score, reason_ko) = if is_benign_backup_confounder {
            (
                "정상 Azure Backup/DR 스냅샷 생성 (교란변수 통제로 악의적 탈취 오탐 차단)",
                0.15,
                format!(
                    "정확 일치 검증된 Azure 공식 백업 주체(`{}`)의 비공개·잠금 스냅샷 작업이며 `beginGetAccess`·`AllowAll`·권한상승·대량폭주가 없어 정상 백업 교란변수로 분류했습니다.",
                    sig.actor_id
                ),
            )
        } else if mass_snapshot_burst {
            (
                "단시간 대량 VM 디스크 스냅샷 덤프 폭주(Mass Disk Harvesting) 탐지",
                0.96,
                format!(
                    "행위자 `{}`가 10분 이내에 {burst_count}건의 디스크 스냅샷 생성을 폭주시켰습니다. 백업 주체 예외를 즉시 해제하고 대량 코드/데이터 덤프로 경보합니다.",
                    sig.actor_id
                ),
            )
        } else if preceded_by_rbac {
            (
                "RBAC 권한 상승 직후 비인가 VM 디스크 스냅샷 생성 인과 연쇄 탐지",
                0.97,
                format!(
                    "RBAC 권한 상승 직후 1시간 이내에 행위자 `{}`가 `{target}` 스냅샷을 생성했습니다. 탈취한 권한으로 VM 코드·시크릿을 오프라인 복제하려는 고위험 인과 연쇄입니다.",
                    sig.actor_id
                ),
            )
        } else {
            (
                "비인가 주체의 VM 디스크 스냅샷·복원지점 생성 및 오프라인 코드 열람 시도 탐지",
                if cross_vm_or_copy || node_exposed { 0.93 } else { 0.84 },
                format!(
                    "비-백업 또는 미검증·노출 주체 `{}`가 `{target}` 디스크/스냅샷 생성(`{}`)을 수행했습니다. 타 VM 마운트·SAS 발급·PrivateLink 하이재킹 위험을 즉시 읽기전용 프로브로 검증해야 합니다.",
                    sig.actor_id, sig.detail
                ),
            )
        };

        if !is_benign_backup_confounder {
            emit_probe(target, &finding_id, reason_ko.clone());
        }
        let causal_grade = if is_benign_backup_confounder {
            "confounder_blocked_backup"
        } else if preceded_by_rbac || cross_vm_or_copy || mass_snapshot_burst {
            "directly_observed"
        } else {
            "hot_tot_probe_required"
        };
        findings.push(AzurePiiExfiltrationFindingContract {
            finding_id,
            pattern_id: String::from(pattern_id),
            pattern_domain: String::from("storage_sas_snapshot"),
            mitre_technique: String::from(if preceded_by_rbac || mass_snapshot_burst {
                "T1078.004"
            } else {
                "T1005"
            }),
            source_pii_resource_id: target.to_string(),
            conduit_resource_id: format!("actor:{}", sig.actor_id),
            egress_sink_kind: String::from("offline_disk_mount_code_read"),
            guard_predicate: format!("{target}::compute_disk_snapshot_locked"),
            probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
            causal_grade: String::from(causal_grade),
            tot_triggered: !is_benign_backup_confounder
                && !(preceded_by_rbac || cross_vm_or_copy || mass_snapshot_burst),
            confounder_blocked: is_benign_backup_confounder,
            risk_score: round4(risk_score),
            summary_ko: format!("[{title_ko}] {reason_ko}"),
            execution_authority: false,
            requires_hil_approval: true,
        });
    }

    // === Chain D: Inventory posture gaps on ManagedDisk / DiskSnapshot / VM Image / Gallery ===
    for node in &snapshot.nodes {
        if !matches!(
            node.kind,
            SecurityNodeKind::ManagedDisk | SecurityNodeKind::DiskSnapshot
        ) {
            continue;
        }
        let Some(clean_id) = sanitize_disk_target_id(&node.node_id) else {
            continue;
        };
        let tlow = clean_id.to_ascii_lowercase();
        let guard_key = format!("{clean_id}::compute_disk_snapshot_locked");
        let guard_state = guard_map.get(&guard_key).copied().flatten();
        let unattached = node
            .tags
            .get("disk_state")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("unattached"));
        let cross_sub = node
            .tags
            .get("cross_subscription_source")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
        let active_sas = node
            .tags
            .get("disk_state")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("activesas"));
        let exposed = node.public_network_access_enabled
            || node.is_internet_exposed
            || node.local_auth_enabled
            || cross_sub
            || active_sas
            || guard_state == Some(false);
        if !exposed && !unattached && guard_state == Some(true) {
            continue;
        }
        let (pattern_id, risk, reason_ko): (&'static str, f64, String) = if active_sas || cross_sub {
            (
                "PII-EXF-06",
                0.98,
                format!(
                    "디스크/스냅샷 `{}`에 활성 SAS 상태(`ActiveSAS={active_sas}`) 또는 교차 구독 원본(`cross_sub={cross_sub}`)이 감지되어 즉시 외부 코드/데이터 유출 위험이 존재합니다.",
                    node.name
                ),
            )
        } else if exposed {
            (
                "PII-EXF-58",
                0.90,
                format!(
                    "디스크/스냅샷/이미지 `{}`가 퍼블릭 네트워크(`AllowAll`/암묵적 기본값, PublicAccess={}) 또는 Entra ID 미강제(`dataAccessAuthMode!=AzureActiveDirectory`, local_auth={}) 상태여서 SAS URL 탈취 시 인터넷에서 바로 다운로드할 수 있습니다.",
                    node.name, node.public_network_access_enabled, node.local_auth_enabled
                ),
            )
        } else {
            (
                "PII-EXF-60",
                0.72,
                format!(
                    "미연결(Unattached={unattached}) 또는 보안 가드 미관측 디스크/스냅샷 `{}`에 잔존 코드·시크릿이 방치되어 있어 읽기전용 ARM 프로브 검증이 필요합니다.",
                    node.name
                ),
            )
        };
        if !emitted_keys.insert((tlow, pattern_id)) {
            continue;
        }
        let finding_id = format!(
            "disk-exfil-posture-{}",
            &compute_hot_canonical_digest_hex(&[
                ("sub", &snapshot.subscription_id),
                ("node", clean_id),
                ("pat", pattern_id),
            ])[..12]
        );
        emit_probe(clean_id, &finding_id, reason_ko.clone());
        findings.push(AzurePiiExfiltrationFindingContract {
            finding_id,
            pattern_id: String::from(pattern_id),
            pattern_domain: String::from("storage_sas_snapshot"),
            mitre_technique: String::from("T1530"),
            source_pii_resource_id: clean_id.to_string(),
            conduit_resource_id: clean_id.to_string(),
            egress_sink_kind: String::from("disk_snapshot_sas_export"),
            guard_predicate: guard_key,
            probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
            causal_grade: String::from(if active_sas || cross_sub {
                "directly_observed"
            } else if exposed {
                "structural_absence_confirmed"
            } else {
                "hot_tot_probe_required"
            }),
            tot_triggered: !exposed,
            confounder_blocked: false,
            risk_score: round4(risk),
            summary_ko: format!(
                "[Managed Disk·Snapshot 퍼블릭 노출(AllowAll)·미인증 SAS·방치 디스크 코드 유출 위험] {reason_ko}"
            ),
            execution_authority: false,
            requires_hil_approval: true,
        });
    }

    findings.sort_by(|a, b| {
        b.risk_score
            .total_cmp(&a.risk_score)
            .then_with(|| a.finding_id.cmp(&b.finding_id))
    });
    findings.truncate(MAX_DISK_SNAPSHOT_FINDINGS);

    (findings, extra_probes)
}
