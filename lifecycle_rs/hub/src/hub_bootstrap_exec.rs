// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Fail-closed Azure 2x2 Bootstrap execution engine for Lifecycle Hub (`/setup`).
//!
//! Responsibilities:
//! - Build strict shell-free argv for `scripts/deployment/azure/deploy-console-azure.sh`,
//! - Redact credential/secret patterns from bounded log tails (`<= 32 KiB`),
//! - Parse independently verified `https://` Console URLs only from `READY` output,
//! - Probe read-only active Azure CLI account summary (`az account show`) with short timeout,
//! - Run bounded background execution jobs without overlapping runs.

use crate::hub_bootstrap::{is_valid_azure_region, validate_bootstrap_matrix};
use crate::hub_state::{format_unix_rfc3339, now_unix_secs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

pub const MAX_EXEC_LOG_TAIL_BYTES: usize = 32 * 1024;
pub const DEFAULT_EXEC_TIMEOUT_SECS: u64 = 1800;
const AZ_PROBE_TIMEOUT_SECS: u64 = 5;

#[path = "hub_bootstrap_stages.rs"]
mod stages;
pub use stages::*;
#[path = "hub_bootstrap_proc.rs"]
mod proc_run;
pub use proc_run::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BootstrapExecutionRecord {
    pub job_id: String,
    pub request_id: String,
    pub review_id: String,
    pub status: String,
    pub dry_run: bool,
    #[serde(default)]
    pub install_target: String,
    pub runtime_platform: String,
    pub database_placement: String,
    pub region: String,
    #[serde(default)]
    pub resource_group: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub exit_code: Option<i32>,
    pub command_preview: String,
    pub console_url: Option<String>,
    pub error_code: Option<String>,
    pub log_tail: String,
    #[serde(default)]
    pub current_stage: Option<String>,
    #[serde(default)]
    pub completed_stages: Vec<String>,
    #[serde(default)]
    pub skipped_stages: Vec<String>,
    #[serde(default)]
    pub repaired_stages: Vec<String>,
    #[serde(default)]
    pub failed_stage: Option<String>,
    #[serde(default)]
    pub resume_from_stage: Option<String>,
    #[serde(default)]
    pub stage_timings: Vec<BootstrapStageTiming>,
    /// `deploy` (default, empty for legacy checkpoints) or `bind_hub_entra`.
    #[serde(default)]
    pub job_kind: String,
    /// Spawned script process-group identity (persisted for restart-safe orphan detection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_process: Option<ChildProcessInfo>,
    /// Operator-facing result notes (e.g. AKS complete without ingress URL, policy not measured).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecCommandSpec {
    pub script_path: PathBuf,
    pub argv: Vec<String>,
    pub dry_run: bool,
    /// Private materialized asset root (removed when the last spec clone drops after the run).
    pub asset_root: Option<std::sync::Arc<MaterializedAssetRoot>>,
}

pub fn build_deploy_console_argv(
    runtime_platform: &str,
    database_placement: &str,
    region: &str,
    dry_run: bool,
) -> Result<Vec<String>, &'static str> {
    build_deploy_console_argv_with_edition(runtime_platform, database_placement, region, None, dry_run)
}

pub fn build_deploy_console_argv_with_edition(
    runtime_platform: &str,
    database_placement: &str,
    region: &str,
    edition: Option<&str>,
    dry_run: bool,
) -> Result<Vec<String>, &'static str> {
    let sel = validate_bootstrap_matrix(runtime_platform, database_placement, "production", region)?;
    if !is_valid_azure_region(&sel.region) {
        return Err("invalid_azure_region");
    }
    let runtime_flag = match sel.runtime_platform.as_str() {
        "container-apps" => "aca",
        "aks" => "aks",
        _ => return Err("unsupported_runtime_platform"),
    };
    let db_flag = match sel.database_placement.as_str() {
        "postgres-flex" => "managed",
        "postgres-aca" | "postgres-aks" => "self-hosted",
        _ => return Err("unsupported_database_placement"),
    };
    let mut argv = vec![
        String::from("--runtime"),
        String::from(runtime_flag),
        String::from("--database"),
        String::from(db_flag),
        String::from("--region"),
        sel.region,
    ];
    if let Some(raw_ed) = edition.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_ed = crate::hub_bootstrap::validate_bootstrap_edition(raw_ed)?;
        argv.push(String::from("--edition"));
        argv.push(valid_ed);
    }
    if dry_run {
        argv.push(String::from("--dry-run"));
    }
    Ok(argv)
}

#[allow(unused_imports)]
pub(crate) use crate::hub_bootstrap_assets::{
    local_script_matches_embedded, EMBEDDED_DEPLOY_SCRIPT, EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT,
};
pub use crate::hub_bootstrap_assets::{
    resolve_deploy_script, resolve_deploy_script_path, resolve_lifecycle_hub_deploy_script,
    resolve_lifecycle_hub_deploy_script_path, MaterializedAssetRoot, ResolvedDeployScript,
};

pub fn prepare_exec_spec(
    runtime_platform: &str,
    database_placement: &str,
    region: &str,
    live_apply_requested: bool,
) -> Result<ExecCommandSpec, &'static str> {
    prepare_exec_spec_with_edition(
        runtime_platform,
        database_placement,
        region,
        None,
        live_apply_requested,
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureClassification {
    pub category: String,
    pub retryable: bool,
    #[serde(default)]
    pub is_handoff: bool,
    pub remediation: String,
    pub remediation_ko: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_role_ko: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_wrong_role_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_wrong_role_note_ko: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_commands: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub allowed_tag_values: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_locations: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_network_mode: Option<String>,
}

const MAX_ERROR_DETAIL_BYTES: usize = 1200;

fn strip_ansi_escapes(raw: &str) -> String {
    stages::normalize_terminal_output(raw)
}

fn truncate_head_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes.saturating_sub(3);
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

fn extract_error_detail(log_text: &str) -> Option<String> {
    let cleaned = strip_ansi_escapes(&redact_log_secrets(log_text));
    stages::extract_error_detail_from_cleaned(&cleaned)
        .map(|s| truncate_head_utf8(&s, MAX_ERROR_DETAIL_BYTES))
}

fn simple_failure(
    category: &str,
    retryable: bool,
    remediation: &str,
    remediation_ko: &str,
    error_detail: Option<String>,
    handoff_commands: Option<String>,
) -> FailureClassification {
    FailureClassification {
        category: String::from(category),
        retryable,
        is_handoff: false,
        remediation: String::from(remediation),
        remediation_ko: String::from(remediation_ko),
        error_detail,
        handoff_role: None,
        handoff_role_ko: None,
        handoff_wrong_role_note: None,
        handoff_wrong_role_note_ko: None,
        handoff_commands,
        missing_tags: Vec::new(),
        allowed_tag_values: BTreeMap::new(),
        ..Default::default()
    }
}

/// Classifies bootstrap deployment error logs into an actionable root-cause category.
#[must_use]
pub fn classify_bootstrap_failure(log_text: &str) -> FailureClassification {
    let lower = log_text.to_ascii_lowercase();
    let handoff = crate::hub_bootstrap_permissions::extract_privileged_handoff_block(log_text);
    let handoff_tag = handoff.as_ref().map(|(t, _)| t.as_str()).unwrap_or("");
    let handoff_cmds = handoff.as_ref().map(|(_, c)| c.clone());
    let error_detail = extract_error_detail(log_text);
    // An explicit handoff tag names the cause, so keywords on earlier lines never override it. A
    // timeout, policy denial or quota error after the handoff block is a new failure and still counts.
    // The check lists its findings itself, and their words must not select another cause.
    if lower.contains("azure would stop this installation (plan check)") {
        return simple_failure(
            "plan_check_failed",
            true,
            "Azure would refuse this deployment, so it stopped before the first change. Correct the items below, then try again. If an item needs your administrator, send them its text.",
            "이대로는 Azure가 배포를 거부하므로 아무것도 바꾸기 전에 멈췄습니다. 아래 항목을 해결한 뒤 다시 시도하세요. 관리자가 처리해야 하는 항목은 내용을 그대로 전달하면 됩니다.",
            None,
            None,
        );
    }
    let recent = if handoff_tag.is_empty() {
        lower.clone()
    } else {
        log_text
            .rsplit_once(crate::hub_bootstrap_permissions::HANDOFF_END_PREFIX)
            .map(|(_, tail)| tail.to_ascii_lowercase())
            .unwrap_or_default()
    };

    if recent.contains("exceeded bounded wall-clock timeout") || recent.contains("executor_timeout") {
        return simple_failure(
            "executor_timeout",
            true,
            "Deployment exceeded bounded timeout. Inspect retained Azure resource group state and resume safely.",
            "배포 제한 시간을 초과했습니다. 보존된 Azure 리소스 그룹 상태를 확인한 뒤 안전하게 재개하세요.",
            error_detail,
            None,
        );
    }
    if recent.contains("requestdisallowedbypolicy")
        || recent.contains("disallowedbypolicy")
        || recent.contains("policyviolation")
    {
        return crate::hub_bootstrap_tags::classify_policy_denial(log_text, error_detail);
    }
    let error_lower = if handoff_tag.is_empty() {
        error_detail.as_deref().unwrap_or("").to_ascii_lowercase()
    } else {
        String::new()
    };
    let err_lower = error_detail
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| lower.clone());
    let has_pg_flex_quota = recent.contains("failed to provision postgresql flexible server")
        || recent.contains("locationisofferrestricted")
        || recent.contains("provisioningdisabled")
        || recent.contains("regioncapacityexceeded")
        || recent.contains("capacityexceeded")
        || recent.contains("insufficient capacity")
        || ((recent.contains("flexibleserver") || recent.contains("dbforpostgresql") || recent.contains("postgresql flexible"))
            && (recent.contains("offer restricted")
                || recent.contains("restricted in this region")
                || recent.contains("provisioning is restricted")
                || recent.contains("not available in region")
                || recent.contains("cannot be provisioned")
                || recent.contains("capacity")));
    let has_quota_error = recent.contains("skunotavailable")
        || recent.contains("quotaexceeded")
        || recent.contains("quota exceeded")
        || recent.contains("operation results in exceeding quota")
        || recent.contains("exceeding approved")
        || recent.contains("insufficient quota")
        || recent.contains("publicipcountlimitreached")
        || has_pg_flex_quota
        || (error_lower.contains("quota")
            && !error_lower.contains("--law-daily-quota-gb")
            && !error_lower.contains("--quota ")
            && !error_lower.contains("quota=1gb"));
    if has_quota_error {
        let (rem_en, rem_ko) = stages::quota_remediation_messages(&lower);
        return simple_failure("quota_or_sku_unavailable", true, rem_en, rem_ko, error_detail, None);
    }
    if let Some(rg_diag) = crate::hub_bootstrap_permissions::classify_rg_creation_handoff(
        handoff_tag, &lower, error_detail.clone(), handoff_cmds.clone(),
    ) {
        return rg_diag;
    }
    if let Some(net_diag) = crate::hub_bootstrap_permissions::classify_private_network_handoff(
        handoff_tag, error_detail.clone(), handoff_cmds.clone(),
    ) {
        return net_diag;
    }
    if (handoff_tag.is_empty() || handoff_tag == "azure_provider_admin")
        && err_lower.contains("allowbringyourownpublicipaddress")
    {
        return stages::public_ip_feature_failure(log_text, error_detail, handoff_cmds);
    }
    if handoff_tag == "azure_provider_admin"
        || (handoff_tag.is_empty()
            && (lower.contains("missingsubscriptionregistration")
                || lower.contains("microsoft.resources/subscriptions/providers/register/action")))
    {
        return FailureClassification {
            category: String::from("azure_provider_registration_denied"),
            retryable: false,
            is_handoff: true,
            remediation: String::from("Deployment paused at the Azure Resource Provider registration checkpoint. Have an Azure Subscription Contributor or Owner run the `az provider register` commands below once, click Verify Handoff, then click Resume."),
            remediation_ko: String::from("배포가 Azure 리소스 공급자(RP) 등록 체크포인트에서 일시 중지되었습니다. Azure 구독 Contributor 또는 Owner 권한 계정으로 아래 `az provider register` 명령을 1회 실행한 뒤 '권한 반영 확인' → '작업 재개'를 누르세요."),
            error_detail,
            handoff_role: Some(String::from("Azure Subscription Contributor or Owner (subscription scope)")),
            handoff_role_ko: Some(String::from("Azure 구독 Contributor 또는 Owner (구독 범위)")),
            handoff_wrong_role_note: Some(String::from("Resource-group-scoped Contributors cannot register subscription-level Azure Resource Providers. Run these commands with a subscription-scoped Contributor or Owner account.")),
            handoff_wrong_role_note_ko: Some(String::from("리소스 그룹(RG) 범위 Contributor 계정으로는 구독 리소스 공급자(RP)를 등록할 수 없습니다. 반드시 구독 범위 Contributor 또는 Owner 계정으로 실행하세요.")),
            handoff_commands: handoff_cmds,
            missing_tags: Vec::new(),
            allowed_tag_values: BTreeMap::new(),
            ..Default::default()
        };
    }
    if handoff_tag == "azure_rbac_admin"
        || (handoff_tag.is_empty()
            && (lower.contains("microsoft.authorization/roleassignments/write")
                || (lower.contains("authorizationfailed") && lower.contains("roleassignments"))))
    {
        return FailureClassification {
            category: String::from("rbac_role_assignment_denied"),
            retryable: false,
            is_handoff: true,
            remediation: String::from("Contributor deployment paused at the Azure RBAC checkpoint (Microsoft.Authorization/roleAssignments/write). Have an Azure Subscription Owner or User Access Administrator run the commands below once, click Verify Handoff, then click Resume."),
            remediation_ko: String::from("Contributor 분리 권한 배포가 Azure RBAC 역할 할당(Microsoft.Authorization/roleAssignments/write) 체크포인트에서 일시 중지되었습니다. Azure 구독 Owner 또는 User Access Administrator 권한 계정으로 아래 명령을 1회 실행한 뒤 '권한 반영 확인' → '작업 재개'를 누르세요."),
            error_detail,
            handoff_role: Some(String::from("Azure Subscription Owner or User Access Administrator")),
            handoff_role_ko: Some(String::from("Azure 구독 Owner 또는 User Access Administrator")),
            handoff_wrong_role_note: Some(String::from("Do NOT run these commands with an Entra ID-only admin account (such as Cloud Application Administrator) or a Contributor account. Azure subscription RBAC write permission is required.")),
            handoff_wrong_role_note_ko: Some(String::from("Entra ID 전용 관리자(예: Cloud Application Administrator)나 Contributor 계정으로는 실행할 수 없습니다. 반드시 Azure 구독의 Owner 또는 User Access Administrator 계정으로 실행하세요.")),
            handoff_commands: handoff_cmds,
            missing_tags: Vec::new(),
            allowed_tag_values: BTreeMap::new(),
            ..Default::default()
        };
    }
    if handoff_tag.is_empty() {
        if let Some((cat, retryable, rem_en, rem_ko)) = stages::classify_named_cause(&err_lower) {
            return simple_failure(cat, retryable, rem_en, rem_ko, error_detail, None);
        }
    }
    if handoff_tag == "entra_app_admin"
        || lower.contains("authorization_requestdenied")
        || err_lower.contains("insufficient privileges")
    {
        if err_lower.contains("aadsts7000215") {
            // The app exists; only its secret file is wrong. Asking for an App ID would hide that.
            if let Some((_, _, rem_en, rem_ko)) = stages::classify_named_cause(&err_lower) {
                let mut failure = simple_failure("entra_app_permission_denied", false, rem_en, rem_ko, error_detail, handoff_cmds);
                failure.is_handoff = true;
                return failure;
            }
        }
        return FailureClassification {
            category: String::from("entra_app_permission_denied"),
            retryable: false,
            is_handoff: true,
            remediation: String::from("Deployment paused at the Microsoft Entra ID app registration checkpoint. Have an Entra Application Administrator or Cloud Application Administrator run the commands below once (or use an app that already exists), enter its App ID in the Entra App ID field below, click Verify Handoff, then click Resume."),
            remediation_ko: String::from("배포가 Microsoft Entra ID 앱 등록 체크포인트에서 일시 중지되었습니다. Entra 앱 관리자(Cloud Application Administrator 등) 계정으로 아래 명령을 1회 실행하거나 기존 앱을 준비하고, 아래 Entra App ID 칸에 App ID를 입력한 뒤 '권한 반영 확인' → '작업 재개'를 누르세요."),
            error_detail,
            handoff_role: Some(String::from("Entra Application Developer or Cloud Application Administrator")),
            handoff_role_ko: Some(String::from("Entra Application Developer 또는 Cloud Application Administrator")),
            handoff_wrong_role_note: Some(String::from("This checkpoint requires Microsoft Entra ID directory permission (not Azure subscription Contributor/Owner alone).")),
            handoff_wrong_role_note_ko: Some(String::from("이 체크포인트는 Azure 구독 권한이 아니라 Microsoft Entra ID 디렉터리 앱 관리 권한이 필요합니다.")),
            handoff_commands: handoff_cmds,
            missing_tags: Vec::new(),
            allowed_tag_values: BTreeMap::new(),
            ..Default::default()
        };
    }
    if let Some((cat, rem_en, rem_ko)) = stages::classify_console_ingress_ip_restriction(&err_lower)
        .or_else(|| stages::classify_console_ingress_ip_restriction(&lower))
    {
        return simple_failure(cat, true, rem_en, rem_ko, error_detail, None);
    }
    if let Some((cat, rem_en, rem_ko)) = stages::classify_pending_delete_failure(&err_lower)
        .or_else(|| stages::classify_pending_delete_failure(&lower))
    {
        return simple_failure(cat, true, rem_en, rem_ko, error_detail, None);
    }
    if let Some((cat, rem_en, rem_ko)) = stages::classify_transient_dns_failure(&err_lower)
        .or_else(|| stages::classify_transient_dns_failure(&lower))
    {
        return simple_failure(cat, true, rem_en, rem_ko, error_detail, None);
    }
    if let Some((rem_en, rem_ko)) = stages::classify_transient_in_progress(&err_lower)
        .or_else(|| stages::classify_transient_in_progress(&lower))
    {
        return FailureClassification {
            category: String::from("transient_in_progress"),
            retryable: true,
            remediation: rem_en,
            remediation_ko: rem_ko,
            error_detail,
            ..Default::default()
        };
    }
    if err_lower.contains("authorizationfailed") || err_lower.contains("forbidden") {
        return simple_failure(
            "rbac_denied",
            false,
            "Signed-in Azure identity lacks permissions for the failed action/scope (see error detail below). For RG-scoped Contributor deployments, ensure the target resource group already exists; for Entra app registration or RBAC delegation, use the appropriate admin role. If the role was granted only a few minutes ago, wait and try again.",
            "로그인된 Azure 계정에 실패한 액션/스코프의 권한이 부족합니다(아래 오류 원문 참고). RG 범위 Contributor 배포인 경우 대상 리소스 그룹이 미리 생성되어 있어야 하며, Entra 앱 등록이나 RBAC 역할 할당은 해당 관리자 권한이 필요합니다. 방금 역할을 부여했다면 반영에 몇 분이 걸리니 잠시 뒤 다시 시도하세요.",
            error_detail,
            handoff_cmds,
        );
    }
    let has_acr_pull_error = lower.contains("unauthorized: authentication required")
        || lower.contains("imagepullbackoff")
        || lower.contains("errimagepull")
        || lower.contains("failed to pull image")
        || lower.contains("unable to pull image")
        || lower.contains("never started, because azure could not get its image")
        || (lower.contains("invalidparametervalueincontainertemplate") && lower.contains("registry"))
        || lower.lines().any(|line| {
            let trimmed = line.trim();
            trimmed.contains("acrpull")
                && !trimmed.contains("rbac verified:")
                && (trimmed.contains("error")
                    || trimmed.contains("failed")
                    || trimmed.contains("denied")
                    || trimmed.contains("missing")
                    || trimmed.contains("propagat"))
        });
    if has_acr_pull_error {
        return simple_failure(
            "acr_pull_rbac_propagation",
            true,
            "Container Apps could not pull the image from ACR using Managed Identity. AcrPull RBAC or Private Endpoint/DNS rules may still be propagating, or ACR network rules blocked the pull. Wait 30-60 seconds, verify ACR Private Endpoint/DNS and AcrPull RBAC, then resume.",
            "관리 ID로 ACR 이미지를 가져오지 못했습니다. AcrPull RBAC 또는 Private Endpoint/DNS 전파가 진행 중이거나, ACR 네트워크 규칙으로 풀(Pull)이 차단되었을 수 있습니다. 30~60초 후 Private Endpoint·DNS 및 AcrPull 권한을 확인하고 작업을 재개하세요.",
            error_detail,
            None,
        );
    }
    if let Some((cat, rem_en, rem_ko)) = stages::classify_db_readiness_or_migration_failure(&err_lower)
        .or_else(|| stages::classify_db_readiness_or_migration_failure(&lower))
    {
        return simple_failure(cat, true, rem_en, rem_ko, error_detail, None);
    }
    if err_lower.contains("az login") || err_lower.contains("aadsts") || err_lower.contains("token has expired") {
        return simple_failure(
            "azure_auth_expired",
            true,
            "Azure CLI authentication expired. Re-authenticate with `az login` and refresh subscriptions.",
            "Azure CLI 인증 세션이 만료되었습니다. `az login`으로 다시 로그인한 뒤 구독을 새로고침하세요.",
            error_detail,
            None,
        );
    }
    if lower.contains("password authentication failed") || lower.contains("postgresql migration failed") {
        return simple_failure(
            "database_migration_or_auth",
            false,
            "PostgreSQL connection or migration failed. Verify firewall rules and existing credentials without deleting persistent storage.",
            "PostgreSQL 접속 또는 마이그레이션에 실패했습니다. 영구 스토리지를 삭제하지 말고 방화벽과 기존 자격증명을 점검하세요.",
            error_detail,
            None,
        );
    }
    if let Some((cat, rem_en, rem_ko)) = stages::classify_changed_installation(&lower, &err_lower) {
        return simple_failure(cat, false, rem_en, rem_ko, error_detail, None);
    }
    if lower.contains("fdai_immutable_drift")
        || lower.contains("cannot be converted to --network-mode")
        || lower.contains("cannot be attached to a vnet in place")
        || lower.contains("cannot change kind in place")
        || lower.contains("cannot move region in place")
    {
        return simple_failure(
            "immutable_resource_drift",
            false,
            "An existing stateful or immutable Azure resource conflicts with the requested installation configuration (see error detail below). Automatic deletion is blocked to protect data — choose a new resource group/name or remove the conflicting resource manually before resuming.",
            "기존 Azure 리소스의 불변 속성(리전, 네트워크 모드, Storage 종류 또는 Failed 상태)이 현재 설치 설정과 충돌합니다(아래 오류 원문 참고). 데이터 보호를 위해 자동 삭제하지 않았으므로, 새 리소스 그룹/이름을 선택하거나 충돌 리소스를 수동 정리한 뒤 재개하세요.",
            error_detail,
            None,
        );
    }
    if lower.contains("unrecognized arguments")
        || lower.contains("the following arguments are required")
        || lower.contains("misspelled or not recognized")
        || lower.contains("shorthand syntax error")
        || lower.contains("failed to parse '--")
    {
        return simple_failure(
            "azure_cli_argument_error",
            false,
            "Azure CLI does not support an option that the installation uses (see error detail below). Update it with `az upgrade`, then click Resume.",
            "설치에 쓰는 옵션을 이 Azure CLI 버전이 지원하지 않습니다(아래 오류 원문 참고). `az upgrade`로 업데이트한 뒤 '작업 재개'를 누르세요.",
            error_detail,
            None,
        );
    }
    if let Some((cat, rem_en, rem_ko)) = stages::classify_aca_managed_env_network_failure(&lower) {
        return simple_failure(cat, true, rem_en, rem_ko, error_detail, None);
    }
    if err_lower.contains("privateendpoint")
        || err_lower.contains("private-endpoint")
        || err_lower.contains("privatedns")
        || err_lower.contains("private-dns")
        || err_lower.contains("privatelink.")
        || err_lower.contains("internal-only")
    {
        return simple_failure(
            "private_networking_error",
            false,
            "Private Endpoint or Private DNS provisioning failed. Check Network Contributor / Private DNS Zone permissions, VNet CIDR size, and whether the existing ACA environment or ACR SKU conflicts with Private mode.",
            "Private Endpoint 또는 Private DNS 구성에 실패했습니다. Network Contributor / Private DNS Zone 권한, VNet CIDR 크기, 그리고 기존 ACA 환경/ACR SKU가 Private 모드와 충돌하지 않는지 확인하세요.",
            error_detail,
            None,
        );
    }
    if err_lower.contains("stencil-profile") || err_lower.contains("invalid stencil") {
        return simple_failure(
            "stencil_profile_invalid",
            false,
            "Stencil profile JSON failed schema validation. Validate it with `fdai-console-v1 --validate-stencil` first.",
            "Stencil 프로필 JSON 검증에 실패했습니다. `fdai-console-v1 --validate-stencil`로 먼저 확인하세요.",
            error_detail,
            None,
        );
    }
    if stages::has_http_429_throttling(&err_lower) || stages::has_http_429_throttling(&lower) {
        return simple_failure(
            "transient_network_or_throttling",
            true,
            "Transient Azure API throttling or network error occurred. Safe to retry.",
            "일시적인 Azure API 스로틀링 또는 네트워크 오류가 발생했습니다. 안전하게 재시도할 수 있습니다.",
            error_detail,
            None,
        );
    }
    simple_failure(
        "deployment_error",
        false,
        "Read the original error below, and correct its cause. Then start again: finished stages are only checked. The report of this run, under View logs, lists every step, warning and resource.",
        "아래 오류 원문을 확인하고 원인을 조치한 뒤 다시 시작하세요. 끝난 단계는 확인만 합니다. '로그 보기'의 보고서에 모든 단계, 경고, 리소스 상태가 들어 있습니다.",
        error_detail,
        handoff_cmds,
    )
}

/// Checks whether common local CLI dependencies are present on PATH.
#[must_use]
pub fn probe_local_toolchain() -> Value {
    let tools = ["az", "jq", "openssl", "curl", "docker", "kubectl", "psql"];
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();
    let mut found = serde_json::Map::new();
    for tool in tools {
        let present = dirs.iter().any(|d| d.join(tool).is_file());
        found.insert(String::from(tool), Value::Bool(present));
    }
    Value::Object(found)
}

/// RAII guard that removes an ephemeral bootstrap temp file when dropped (including on abort/error).
#[derive(Debug)]
pub struct EphemeralFileGuard {
    path: PathBuf,
}

impl EphemeralFileGuard {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for EphemeralFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Writes an uploaded Stencil profile JSON into an isolated `0600` temp file (via `create_new`)
/// inside the private `0700` bootstrap dir and returns a RAII guard that removes it on drop.
pub fn write_ephemeral_stencil_profile_guard(
    job_id: &str,
    raw_json: &str,
) -> Result<EphemeralFileGuard, &'static str> {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static STENCIL_SEQ: AtomicU64 = AtomicU64::new(0);

    if raw_json.is_empty() || raw_json.len() > 256 * 1024 {
        return Err("stencil_profile_invalid_size");
    }
    let clean_job: String = job_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(32)
        .collect();
    let dir = crate::hub_bootstrap_assets::private_bootstrap_base_dir()
        .map_err(|_| "stencil_profile_tmp_write_failed")?;
    for _ in 0..8 {
        let seq = STENCIL_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(
            "fdai-bootstrap-stencil-{}-{clean_job}-{seq}.json",
            std::process::id()
        ));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(mut file) => {
                if file.write_all(raw_json.as_bytes()).is_err() || file.sync_all().is_err() {
                    let _ = fs::remove_file(&path);
                    return Err("stencil_profile_tmp_write_failed");
                }
                return Ok(EphemeralFileGuard::new(path));
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("stencil_profile_tmp_write_failed"),
        }
    }
    Err("stencil_profile_tmp_write_failed")
}

/// Writes an uploaded Stencil profile JSON into an isolated `0600` temp file for the deploy script.
pub fn write_ephemeral_stencil_profile_file(
    job_id: &str,
    raw_json: &str,
) -> Result<PathBuf, &'static str> {
    let guard = write_ephemeral_stencil_profile_guard(job_id, raw_json)?;
    let path = guard.path.clone();
    std::mem::forget(guard);
    Ok(path)
}

pub fn prepare_exec_spec_with_edition(
    runtime_platform: &str,
    database_placement: &str,
    region: &str,
    edition: Option<&str>,
    live_apply_requested: bool,
) -> Result<ExecCommandSpec, &'static str> {
    prepare_exec_spec_with_options(
        runtime_platform,
        database_placement,
        region,
        edition,
        None,
        None,
        live_apply_requested,
    )
}

pub struct BootstrapExecTarget<'a> {
    pub runtime_platform: &'a str,
    pub database_placement: &'a str,
    pub deployment_mode: Option<&'a str>,
    pub region: &'a str,
    pub subscription_id: Option<&'a str>,
    pub resource_group: Option<&'a str>,
    pub resource_tags: Option<&'a std::collections::BTreeMap<String, String>>,
    pub vnet_name: Option<&'a str>,
    pub vnet_cidr: Option<&'a str>,
    pub network_access_mode: Option<&'a str>,
    pub private_dns_mode: Option<&'a str>,
    pub private_dns_resource_group: Option<&'a str>,
    pub console_allowed_cidrs: Option<&'a str>,
    pub egress: Option<&'a crate::hub_bootstrap_egress::EgressProfile>,
    pub observe: Option<&'a crate::hub_bootstrap_observe::ObserveProfile>,
    pub ai_model: Option<crate::hub_bootstrap_ai_model::AiModelMode>,
    /// `None` leaves the choice to the installer: the stored one of the resource group, else on.
    pub installation_report: Option<bool>,
    pub console_entra_app_id: Option<&'a str>,
    pub console_owner_id: Option<&'a str>,
    pub naming: Option<&'a crate::hub_bootstrap_naming::NamingConvention>,
    pub planned_resources: Option<&'a [crate::hub_bootstrap_naming::PlannedResourceName]>,
    pub release_hub_url: Option<&'a str>,
    pub release_version: Option<&'a str>,
    pub release_channel: Option<&'a str>,
    pub edition: Option<&'a str>,
    pub default_lang: Option<&'a str>,
    pub stencil_profile_path: Option<&'a Path>,
    pub live_apply_requested: bool,
}

pub fn prepare_exec_spec_with_options(
    runtime_platform: &str,
    database_placement: &str,
    region: &str,
    edition: Option<&str>,
    default_lang: Option<&str>,
    stencil_profile_path: Option<&Path>,
    live_apply_requested: bool,
) -> Result<ExecCommandSpec, &'static str> {
    prepare_exec_spec_with_target(&BootstrapExecTarget {
        runtime_platform, database_placement, deployment_mode: None, region,
        subscription_id: None, resource_group: None, resource_tags: None,
        vnet_name: None, vnet_cidr: None, network_access_mode: None,
        private_dns_mode: None, private_dns_resource_group: None,
        console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None, console_entra_app_id: None, console_owner_id: None,
        naming: None, planned_resources: None,
        release_hub_url: None, release_version: None, release_channel: None,
        edition, default_lang, stencil_profile_path, live_apply_requested,
    })
}

pub fn prepare_exec_spec_with_target(
    target: &BootstrapExecTarget<'_>,
) -> Result<ExecCommandSpec, &'static str> {
    let live_env_enabled = is_live_bootstrap_execute_enabled();
    let dry_run = !(target.live_apply_requested && live_env_enabled);
    let raw_mode = target.deployment_mode.unwrap_or("production").trim();
    let mode_sel = validate_bootstrap_matrix(
        target.runtime_platform,
        target.database_placement,
        raw_mode,
        target.region,
    )?;
    let mut argv = build_deploy_console_argv_with_edition(
        target.runtime_platform,
        target.database_placement,
        target.region,
        target.edition,
        dry_run,
    )?;
    argv.push(String::from("--mode"));
    argv.push(mode_sel.deployment_mode.clone());
    if let Some(raw_sub) = target.subscription_id.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_sub = crate::hub_bootstrap::validate_azure_subscription_id(raw_sub)?;
        if !valid_sub.is_empty() {
            argv.push(String::from("--subscription"));
            argv.push(valid_sub);
        }
    }
    if let Some(raw_rg) = target.resource_group.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_rg = crate::hub_bootstrap::validate_azure_resource_group(raw_rg)?;
        if !valid_rg.is_empty() {
            argv.push(String::from("--resource-group"));
            argv.push(valid_rg);
        }
    }
    let base_tags = crate::hub_bootstrap_tags::fdai_base_tags(&mode_sel.deployment_mode, &mode_sel.region, "control-plane");
    let effective_tags = crate::hub_bootstrap_tags::merge_fdai_base_tags(&base_tags, target.resource_tags.filter(|t| !t.is_empty()))?;
    crate::hub_bootstrap_tags::append_deploy_script_tag_args(&mut argv, &effective_tags)?;
    if let Some(raw) = target.vnet_name.map(str::trim).filter(|s| !s.is_empty()) {
        let valid = crate::hub_bootstrap::validate_vnet_name(raw)?;
        argv.push(String::from("--vnet-name"));
        argv.push(valid);
    }
    if let Some(raw) = target.vnet_cidr.map(str::trim).filter(|s| !s.is_empty()) {
        let valid = crate::hub_bootstrap::validate_vnet_cidr(raw)?;
        argv.push(String::from("--vnet-cidr"));
        argv.push(valid);
    }
    let net_mode = match target.network_access_mode {
        Some(raw) => crate::hub_bootstrap_validation::validate_network_access_mode(raw)?,
        None => String::from("public"),
    };
    crate::hub_bootstrap_validation::validate_vnet_cidr_for_network_mode(
        target.vnet_cidr,
        target.runtime_platform,
        &net_mode,
    )?;
    if net_mode != "public" {
        argv.push(String::from("--network-mode"));
        argv.push(net_mode.clone());
        if target.database_placement == "postgres-flex" {
            argv.push(String::from("--no-allow-azure-services"));
        }
        let dns_mode = match target.private_dns_mode {
            Some(raw) => crate::hub_bootstrap_validation::validate_private_dns_mode(raw)?,
            None => String::from("auto"),
        };
        if dns_mode == "existing" {
            let raw_dns_rg = target
                .private_dns_resource_group
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("private_dns_resource_group_required")?;
            let valid_dns_rg = crate::hub_bootstrap::validate_azure_resource_group(raw_dns_rg)?;
            if valid_dns_rg.is_empty() {
                return Err("private_dns_resource_group_required");
            }
            argv.push(String::from("--private-dns-mode"));
            argv.push(String::from("existing"));
            argv.push(String::from("--private-dns-rg"));
            argv.push(valid_dns_rg);
        }
        let egress = target.egress.cloned().unwrap_or_default();
        argv.extend(egress.cli_args(&net_mode)?);
        if egress.accepts_allowed_cidrs(&net_mode) {
            if let Some(raw_cidrs) = target
                .console_allowed_cidrs
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let valid_cidrs =
                    crate::hub_bootstrap_validation::validate_optional_cidr_list(raw_cidrs)?;
                if !valid_cidrs.is_empty() {
                    argv.push(String::from("--console-allowed-cidrs"));
                    argv.push(valid_cidrs);
                }
            }
        }
    }
    if let Some(observe) = target.observe {
        argv.extend(observe.cli_args()?);
    }
    if let Some(ai_model) = target.ai_model {
        argv.extend(ai_model.cli_args());
    }
    if let Some(report) = target.installation_report {
        argv.extend([String::from("--installation-report"), String::from(if report { "on" } else { "off" })]);
    }
    if let Some(raw_app_id) = target.console_entra_app_id.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_app_id = crate::hub_bootstrap_validation::validate_optional_uuid(raw_app_id, "invalid_console_entra_app_id")?;
        if !valid_app_id.is_empty() { argv.extend([String::from("--entra-app-id"), valid_app_id]); }
    }
    if let Some(raw_owner) = target.console_owner_id.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_owner = crate::hub_bootstrap_validation::validate_optional_console_owner(raw_owner)?;
        if !valid_owner.is_empty() { argv.extend([String::from("--console-owner"), valid_owner]); }
    }
    if let (Some(naming), Some(planned)) = (target.naming, target.planned_resources) {
        crate::hub_bootstrap_naming::append_naming_cli_args(&mut argv, naming, planned)?;
    }
    if !dry_run {
        argv.push(String::from("--yes"));
    }
    if let Some(raw_lang) = target.default_lang.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_lang = crate::hub_bootstrap::validate_bootstrap_lang(raw_lang)?;
        argv.push(String::from("--default-lang"));
        argv.push(valid_lang);
    }
    if let Some(sp) = target.stencil_profile_path {
        let meta = fs::symlink_metadata(sp).map_err(|_| "stencil_profile_not_found")?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("stencil_profile_must_be_regular_file");
        }
        argv.push(String::from("--stencil-profile"));
        argv.push(sp.display().to_string());
    }
    let effective_rh = target
        .release_hub_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("FDAI_RELEASE_HUB_URL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    if let Some(rh_url) = effective_rh {
        if let Ok(valid_rh) = crate::hub_bootstrap::validate_release_hub_url(&rh_url) {
            argv.push(String::from("--release-hub-url"));
            argv.push(valid_rh);
        }
    }
    if let Some(raw_ver) = target.release_version.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_ver = crate::hub_bootstrap_validation::validate_release_version(raw_ver)?;
        if !valid_ver.is_empty() {
            argv.push(String::from("--release-version"));
            argv.push(valid_ver);
        }
    }
    if let Some(raw_ch) = target.release_channel.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_ch = crate::hub_bootstrap_validation::validate_release_channel(raw_ch)?;
        if !valid_ch.is_empty() {
            argv.push(String::from("--channel"));
            argv.push(valid_ch);
        }
    }
    let resolved = resolve_deploy_script()?;
    let runtime_flag = argv.get(1).map(String::as_str).unwrap_or("aca");
    crate::hub_bootstrap_assets::preflight_console_assets(&resolved.path, runtime_flag)?;
    Ok(ExecCommandSpec {
        script_path: resolved.path,
        argv,
        dry_run,
        asset_root: resolved.asset_root,
    })
}

#[derive(Default)]
pub struct LifecycleHubExecTarget<'a> {
    pub region: &'a str,
    pub database_placement: &'a str,
    pub deployment_mode: Option<&'a str>,
    pub subscription_id: Option<&'a str>,
    pub resource_group: Option<&'a str>,
    pub resource_tags: Option<&'a std::collections::BTreeMap<String, String>>,
    pub vnet_name: Option<&'a str>,
    pub vnet_cidr: Option<&'a str>,
    pub network_access_mode: Option<&'a str>,
    pub private_dns_mode: Option<&'a str>,
    pub private_dns_resource_group: Option<&'a str>,
    pub allowed_cidrs: Option<&'a str>,
    pub egress: Option<&'a crate::hub_bootstrap_egress::EgressProfile>,
    pub naming: Option<&'a crate::hub_bootstrap_naming::NamingConvention>,
    pub planned_resources: Option<&'a [crate::hub_bootstrap_naming::PlannedResourceName]>,
    pub hub_app_name: Option<&'a str>,
    pub hub_image: Option<&'a str>,
    pub release_hub_url: Option<&'a str>,
    pub entra_tenant_id: Option<&'a str>,
    pub entra_client_id: Option<&'a str>,
    pub entra_operator_scope: Option<&'a str>,
    pub entra_operator_ids: Option<&'a str>,
    pub bind_entra_only: bool,
    pub live_apply_requested: bool,
}

pub fn prepare_lifecycle_hub_exec_spec(
    target: &LifecycleHubExecTarget<'_>,
) -> Result<ExecCommandSpec, &'static str> {
    let live_env_enabled = is_live_bootstrap_execute_enabled();
    let dry_run = !(target.live_apply_requested && live_env_enabled);
    let clean_region = target.region.trim().to_ascii_lowercase();
    if !is_valid_azure_region(&clean_region) {
        return Err("invalid_azure_region");
    }
    let clean_mode = match target
        .deployment_mode
        .unwrap_or("production")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "" | "production" => "production",
        "test" => "test",
        _ => return Err("unsupported_deployment_mode"),
    };
    let db_flag = match target.database_placement.trim().to_ascii_lowercase().as_str() {
        "" | "postgres-aca" | "self-hosted" | "embedded-files" => "embedded-files",
        "postgres-flex" | "managed" => "managed",
        _ => return Err("unsupported_database_placement"),
    };

    let valid_tid = match target.entra_tenant_id {
        Some(raw) => crate::hub_bootstrap_validation::validate_optional_uuid(
            raw,
            "invalid_entra_tenant_id",
        )?,
        None => String::new(),
    };
    let valid_cid = match target.entra_client_id {
        Some(raw) => crate::hub_bootstrap_validation::validate_optional_uuid(
            raw,
            "invalid_entra_client_id",
        )?,
        None => String::new(),
    };
    if valid_tid.is_empty() != valid_cid.is_empty() {
        return Err("entra_tenant_and_client_must_be_paired");
    }
    if target.bind_entra_only && valid_tid.is_empty() {
        return Err("entra_tenant_and_client_required");
    }

    let mut argv = Vec::new();
    if target.bind_entra_only {
        argv.push(String::from("--bind-entra-only"));
    } else {
        argv.push(String::from("--region"));
        argv.push(clean_region.clone());
        argv.push(String::from("--database"));
        argv.push(String::from(db_flag));
        argv.push(String::from("--mode"));
        argv.push(String::from(clean_mode));
    }

    if let Some(raw_sub) = target.subscription_id.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_sub = crate::hub_bootstrap::validate_azure_subscription_id(raw_sub)?;
        if !valid_sub.is_empty() {
            argv.push(String::from("--subscription"));
            argv.push(valid_sub);
        }
    }
    if let Some(raw_rg) = target.resource_group.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_rg = crate::hub_bootstrap::validate_azure_resource_group(raw_rg)?;
        if !valid_rg.is_empty() {
            argv.push(String::from("--resource-group"));
            argv.push(valid_rg);
        }
    }
    if !target.bind_entra_only {
        let base_tags =
            crate::hub_bootstrap_tags::fdai_base_tags(clean_mode, &clean_region, "ops-bootstrap");
        let effective_tags = crate::hub_bootstrap_tags::merge_fdai_base_tags(
            &base_tags,
            target.resource_tags.filter(|t| !t.is_empty()),
        )?;
        crate::hub_bootstrap_tags::append_deploy_script_tag_args(&mut argv, &effective_tags)?;
        crate::hub_bootstrap_naming::append_lifecycle_hub_network_and_naming_args(&mut argv, target)?;
    } else {
        crate::hub_bootstrap_naming::append_lifecycle_hub_bind_entra_network_args(&mut argv, target)?;
    }
    if let Some(raw_app) = target.hub_app_name.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_app = crate::hub_bootstrap_validation::validate_optional_hub_app_name(raw_app)?;
        if !valid_app.is_empty() {
            argv.push(String::from("--hub-app-name"));
            argv.push(valid_app);
        }
    }
    if !target.bind_entra_only {
        if let Some(raw_img) = target.hub_image.map(str::trim).filter(|s| !s.is_empty()) {
            let valid_img = crate::hub_bootstrap_validation::validate_optional_hub_image(raw_img)?;
            if !valid_img.is_empty() {
                argv.push(String::from("--hub-image"));
                argv.push(valid_img);
            }
        }
        if let Some(raw_rh) = target.release_hub_url.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(valid_rh) = crate::hub_bootstrap::validate_release_hub_url(raw_rh) {
                argv.push(String::from("--release-hub-url"));
                argv.push(valid_rh);
            }
        }
    }
    if !valid_tid.is_empty() {
        argv.push(String::from("--entra-tenant-id"));
        argv.push(valid_tid);
        argv.push(String::from("--entra-client-id"));
        argv.push(valid_cid);
        if let Some(raw_scope) = target.entra_operator_scope.map(str::trim).filter(|s| !s.is_empty())
        {
            let valid_scope =
                crate::hub_bootstrap_validation::validate_optional_operator_scope(raw_scope)?;
            if !valid_scope.is_empty() {
                argv.push(String::from("--entra-operator-scope"));
                argv.push(valid_scope);
            }
        }
        if let Some(raw_oids) = target.entra_operator_ids.map(str::trim).filter(|s| !s.is_empty()) {
            let valid_oids = crate::hub_bootstrap_validation::validate_optional_uuid_list(
                raw_oids,
                "invalid_entra_operator_ids",
            )?;
            if !valid_oids.is_empty() {
                argv.push(String::from("--entra-operator-ids"));
                argv.push(valid_oids);
            }
        }
    }

    if dry_run {
        argv.push(String::from("--dry-run"));
    } else if !target.bind_entra_only {
        argv.push(String::from("--yes"));
    }

    let resolved = resolve_lifecycle_hub_deploy_script()?;
    Ok(ExecCommandSpec {
        script_path: resolved.path,
        argv,
        dry_run,
        asset_root: resolved.asset_root,
    })
}

#[must_use]
pub fn redact_log_secrets(raw: &str) -> String {
    let normalized = stages::normalize_terminal_output(raw);
    let redacted = stages::redact_multiline_secrets(
        &normalized,
        "[REDACTED]",
        "[REDACTED_PRIVATE_KEY_MATERIAL]",
    );
    truncate_tail_utf8(&redacted, MAX_EXEC_LOG_TAIL_BYTES)
}

fn truncate_tail_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut start = s.len().saturating_sub(max_bytes);
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    s[start..].to_string()
}

/// Script-specific readiness line prefixes (generic `READY` text elsewhere is ignored).
const READY_LINE_PREFIXES: &[&str] = &[
    "[deploy-console-azure] READY",
    "LIFECYCLE_HUB_READY ",
    "LIFECYCLE_HUB_ENTRA_BOUND READY ",
];
const DEPLOY_COMPLETE_MARKER: &str = "FDAI_DEPLOY_COMPLETE";

fn validate_https_url_token(tok: &str) -> Option<String> {
    let trimmed = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '"' | '\''));
    let rest = trimmed.strip_prefix("https://")?;
    let host = rest.split('/').next().unwrap_or("");
    let valid = !host.is_empty()
        && !trimmed.contains("..")
        && trimmed.len() <= 256
        && trimmed.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'-' | b'_' | b'[' | b']')
        });
    valid.then(|| trimmed.trim_end_matches('/').to_string())
}

fn strip_ready_prefix(line: &str) -> Option<&str> {
    let t = line.trim_start();
    READY_LINE_PREFIXES
        .iter()
        .find_map(|p| t.strip_prefix(p))
}

/// Explicit completion marker emitted by deploy scripts:
/// `FDAI_DEPLOY_COMPLETE url=<https-url-or-empty> runtime=<aca|aks>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeployCompletion {
    pub url: Option<String>,
    pub runtime: Option<String>,
}

#[must_use]
pub fn parse_deploy_complete_marker(output: &str) -> Option<DeployCompletion> {
    for line in output.lines().rev() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix(DEPLOY_COMPLETE_MARKER) else {
            continue;
        };
        if !(rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t')) {
            continue;
        }
        let mut out = DeployCompletion::default();
        for kv in rest.split_whitespace() {
            if let Some(v) = kv.strip_prefix("url=") {
                out.url = validate_https_url_token(v);
            } else if let Some(v) = kv.strip_prefix("runtime=") {
                let rt = v.trim().to_ascii_lowercase();
                if matches!(rt.as_str(), "aca" | "aks") {
                    out.runtime = Some(rt);
                }
            }
        }
        return Some(out);
    }
    None
}

/// Detects deploy completion: explicit `FDAI_DEPLOY_COMPLETE` marker first, else a
/// script-specific READY line (AKS READY lines carry no URL; that is still complete).
#[must_use]
pub fn detect_deploy_completion(output: &str) -> Option<DeployCompletion> {
    if let Some(marker) = parse_deploy_complete_marker(output) {
        return Some(marker);
    }
    for line in output.lines().rev() {
        let Some(rest) = strip_ready_prefix(line) else {
            continue;
        };
        let runtime = if rest.trim_start().starts_with("(AKS") {
            Some(String::from("aks"))
        } else if rest.trim_start().starts_with("(ACA") {
            Some(String::from("aca"))
        } else {
            None
        };
        return Some(DeployCompletion {
            url: rest.split_whitespace().find_map(validate_https_url_token),
            runtime,
        });
    }
    None
}

#[must_use]
pub fn extract_verified_console_url(output: &str) -> Option<String> {
    if let Some(url) = parse_deploy_complete_marker(output).and_then(|c| c.url) {
        return Some(url);
    }
    for line in output.lines().rev() {
        let Some(rest) = strip_ready_prefix(line) else {
            continue;
        };
        if let Some(url) = rest.split_whitespace().find_map(validate_https_url_token) {
            return Some(url);
        }
    }
    None
}

pub async fn run_exec_spec(spec: &ExecCommandSpec, timeout_secs: u64) -> (i32, String, Option<String>) {
    run_exec_spec_with_serial(spec, timeout_secs, None).await
}

pub async fn run_exec_spec_with_serial(
    spec: &ExecCommandSpec,
    timeout_secs: u64,
    serial: Option<String>,
) -> (i32, String, Option<String>) {
    run_exec_spec_streaming(spec, timeout_secs, serial, |_| {}).await
}

#[must_use]
pub fn is_live_bootstrap_execute_enabled() -> bool {
    std::env::var("FDAI_BOOTSTRAP_EXECUTE")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

#[must_use]
pub fn probe_workstation_azure_accounts(
    preferred_principal: Option<&str>,
    preferred_tenant: Option<&str>,
) -> Vec<Value> {
    let Some(target) = crate::hub_security_helpers::azure_profile_path() else {
        return Vec::new();
    };
    let Ok(meta) = fs::metadata(&target) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return Vec::new();
    }
    let Ok(raw) = fs::read(&target) else {
        return Vec::new();
    };
    let text = std::str::from_utf8(&raw)
        .unwrap_or("")
        .trim_start_matches('\u{feff}');
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(subs) = doc.get("subscriptions").and_then(Value::as_array) else {
        return Vec::new();
    };
    let pref_user = preferred_principal
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let pref_tid = preferred_tenant
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let observed = format_unix_rfc3339(now_unix_secs());
    let mut ranked: Vec<(u8, Value)> = Vec::new();
    for sub in subs {
        let id = sub.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let name = sub.get("name").and_then(Value::as_str).unwrap_or("").trim();
        let tid = sub
            .get("tenantId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let state = sub
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("Enabled")
            .trim();
        let user = sub
            .get("user")
            .and_then(|u| u.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let is_default = sub
            .get("isDefault")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if id.is_empty()
            || name.is_empty()
            || name.to_ascii_lowercase().starts_with("n/a(")
            || (!tid.is_empty() && id.eq_ignore_ascii_case(tid))
        {
            continue;
        }
        let user_match = pref_user
            .as_deref()
            .is_some_and(|p| user.eq_ignore_ascii_case(p));
        let tid_match = pref_tid
            .as_deref()
            .is_some_and(|t| tid.eq_ignore_ascii_case(t));
        // When an explicit Entra principal or tenant is active, never bind a different principal's subscription.
        if (pref_user.is_some() || pref_tid.is_some()) && !user_match && !tid_match {
            continue;
        }
        let is_enabled = state.eq_ignore_ascii_case("enabled");
        let rank = match (is_default, user_match && tid_match, user_match || tid_match, is_enabled) {
            (true, true, _, true) => 0,
            (true, _, true, true) => 1,
            (true, _, _, true) => 2,
            (false, true, _, true) => 3,
            (false, _, true, true) => 4,
            (false, _, _, true) => 5,
            _ => 6,
        };
        ranked.push((
            rank,
            json!({
                "id": id,
                "name": name,
                "subscription_id": id,
                "subscription_name": name,
                "tenant_id": tid,
                "state": state,
                "user": user,
                "is_default": is_default,
                "observed_at": observed,
            }),
        ));
    }
    ranked.sort_by_key(|(r, _)| *r);
    ranked.into_iter().map(|(_, v)| v).collect()
}

pub use crate::hub_bootstrap_identity::{
    account_identity_key, extract_jwt_oid_claim, is_managed_identity_account,
    is_managed_identity_principal, parse_device_code_prompt, probe_active_principal_oid,
    run_az_login_interactive, run_az_login_managed_identity, sync_hub_entra_from_account,
    validate_managed_identity_id,
};

pub async fn probe_active_azure_accounts() -> Vec<Value> {
    probe_active_azure_accounts_with_preference(None, None).await
}

pub async fn probe_active_azure_accounts_with_preference(
    preferred_principal: Option<&str>,
    preferred_tenant: Option<&str>,
) -> Vec<Value> {
    let mut cmd = Command::new("az");
    cmd.args([
        "account",
        "show",
        "--query",
        "{id:id,name:name,tenantId:tenantId,state:state,user:user.name,userType:user.type,assignedIdentityInfo:user.assignedIdentityInfo}",
        "-o",
        "json",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true);

    if let Ok(child) = cmd.spawn() {
        if let Ok(Ok(output)) =
            tokio::time::timeout(Duration::from_secs(AZ_PROBE_TIMEOUT_SECS), child.wait_with_output())
                .await
        {
            if output.status.success() {
                if let Ok(val) = serde_json::from_slice::<Value>(&output.stdout) {
                    let id = val.get("id").and_then(Value::as_str).unwrap_or("");
                    let name = val.get("name").and_then(Value::as_str).unwrap_or("");
                    let tid = val.get("tenantId").and_then(Value::as_str).unwrap_or("");
                    let user = val.get("user").and_then(Value::as_str).unwrap_or("");
                    let user_type = val.get("userType").and_then(Value::as_str).unwrap_or("");
                    let assigned_info = val
                        .get("assignedIdentityInfo")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let is_mi = user.eq_ignore_ascii_case("userAssignedIdentity")
                        || user.eq_ignore_ascii_case("systemAssignedIdentity")
                        || assigned_info.is_some();
                    if !id.is_empty() {
                        let matches_tenant = preferred_tenant
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .is_none_or(|t| tid.eq_ignore_ascii_case(t));
                        let matches_principal = preferred_principal
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .is_none_or(|p| user.eq_ignore_ascii_case(p));
                        if matches_tenant && matches_principal {
                            let principal_oid = if is_mi {
                                probe_active_principal_oid().await
                            } else {
                                None
                            };
                            let mut acct = json!({
                                "id": id,
                                "name": name,
                                "subscription_id": id,
                                "subscription_name": name,
                                "tenant_id": tid,
                                "state": val.get("state").and_then(Value::as_str).unwrap_or("Enabled"),
                                "user": user,
                                "user_type": user_type,
                                "is_managed_identity": is_mi,
                                "observed_at": format_unix_rfc3339(now_unix_secs()),
                            });
                            if let Some(info) = assigned_info {
                                acct["assigned_identity_info"] = Value::String(info.to_string());
                            }
                            if let Some(oid) = principal_oid {
                                acct["principal_oid"] = Value::String(oid);
                            }
                            return vec![acct];
                        }
                    }
                }
            }
        }
    }
    probe_workstation_azure_accounts(preferred_principal, preferred_tenant)
}

#[must_use]
pub fn build_bootstrap_telemetry(
    entra_principal: Option<&str>,
    entra_auth_method: Option<&str>,
    accounts: &[Value],
    runtime_platform: &str,
    region: &str,
) -> Value {
    build_bootstrap_telemetry_with_permissions(
        entra_principal,
        entra_auth_method,
        accounts,
        runtime_platform,
        region,
        None,
    )
}

#[must_use]
pub fn build_bootstrap_telemetry_with_permissions(
    entra_principal: Option<&str>,
    entra_auth_method: Option<&str>,
    accounts: &[Value],
    runtime_platform: &str,
    region: &str,
    probe: Option<&crate::hub_bootstrap_permissions::AzurePermissionsProbe>,
) -> Value {
    let account = accounts.first();
    let is_mi = account.is_some_and(is_managed_identity_account);
    let account_user = account
        .and_then(|a| a.get("user"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let human_entra_user = entra_principal
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_managed_identity_principal(s));
    let operator_user = if is_mi {
        human_entra_user.or(account_user)
    } else {
        account_user.or(human_entra_user)
    };
    let managed_identity_info = account
        .and_then(|a| a.get("assigned_identity_info"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let azure_account_type = if is_mi {
        "managed_identity"
    } else if account_user.is_some() {
        "user"
    } else {
        "none"
    };
    let sub_enabled = account
        .and_then(|a| a.get("state"))
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("enabled"));
    let permissions = if let Some(p) = probe {
        let all_verified = p.subscription_role == "verified"
            && p.rbac_delegation == "verified"
            && p.entra_directory == "verified"
            && p.policy_and_providers == "verified";
        json!({
            "verified": all_verified,
            "probed": true,
            "checked_at": p.checked_at,
            "account_connected": operator_user.is_some(),
            "subscription_role": p.subscription_role,
            "permission_scope": p.permission_scope,
            "probed_resource_group": p.probed_resource_group,
            "writable_resource_groups": p.writable_resource_groups,
            "can_register_providers": p.can_register_providers,
            "rbac_delegation": p.rbac_delegation,
            "entra_directory": p.entra_directory,
            "policy_and_providers": p.policy_and_providers,
            "split_privilege_mode": p.split_privilege_mode,
            "registered_providers": p.registered_providers,
            "total_providers": p.total_providers,
            "missing_providers": p.missing_providers,
            "rp_register_commands": p.rp_register_commands,
            "runtime_discovery_registered_providers": p.runtime_discovery_registered_providers,
            "runtime_discovery_total_providers": p.runtime_discovery_total_providers,
            "runtime_discovery_missing_providers": p.runtime_discovery_missing_providers,
            "runtime_discovery_rp_commands": p.runtime_discovery_rp_commands,
            "policy_inspection": p.policy_inspection,
            "detail": p.detail,
            "detail_ko": p.detail_ko,
        })
    } else {
        json!({
            "verified": false,
            "probed": false,
            "account_connected": operator_user.is_some(),
            "subscription_role": if sub_enabled { "verified" } else { "required" },
            "rbac_delegation": "required",
            "entra_directory": if operator_user.is_some() { "unknown" } else { "required" },
            "policy_and_providers": "required",
            "split_privilege_mode": false,
            "registered_providers": 0,
            "total_providers": crate::hub_bootstrap_permissions::REQUIRED_RESOURCE_PROVIDERS.len(),
            "missing_providers": [],
            "rp_register_commands": [],
            "runtime_discovery_registered_providers": 0,
            "runtime_discovery_total_providers": crate::hub_bootstrap_permissions::RUNTIME_DISCOVERY_RESOURCE_PROVIDERS.len(),
            "runtime_discovery_missing_providers": [],
            "runtime_discovery_rp_commands": [],
            "policy_inspection": null,
        })
    };
    json!({
        "operator_user": operator_user,
        "azure_account_user": account_user,
        "azure_account_type": azure_account_type,
        "is_managed_identity": is_mi,
        "managed_identity_info": managed_identity_info,
        "auth_method": entra_auth_method,
        "runtime_platform": runtime_platform,
        "region": region,
        "execute_live_enabled": is_live_bootstrap_execute_enabled(),
        "permissions": permissions,
    })
}

#[must_use]
pub fn build_inspect_summary(
    phase: &str,
    runtime: &str,
    db: &str,
    region: &str,
    account_count: usize,
    exec: Option<&BootstrapExecutionRecord>,
) -> String {
    match exec {
        Some(e) => {
            let stage_note = match e.failed_stage.as_deref() {
                Some(st) => format!(", completed_stages={}, failed_stage={st}", e.completed_stages.len()),
                None if !e.completed_stages.is_empty() => format!(", completed_stages={}", e.completed_stages.len()),
                None => String::new(),
            };
            format!(
                "Inspected retained job {} (status={}, dry_run={}, exit={:?}{stage_note}) for {} + {} in {} ({} account(s)).",
                e.job_id, e.status, e.dry_run, e.exit_code, runtime, db, region, account_count
            )
        }
        None => format!(
            "Inspected bootstrap session (phase={phase}, target={runtime} + {db} in {region}, {account_count} account(s)). No retained execution job yet."
        ),
    }
}

#[must_use]
pub fn build_rollback_plan_payload(runtime: &str, db: &str, region: &str, edition: &str) -> Value {
    build_rollback_plan_payload_with_target(runtime, db, region, edition, None)
}

#[must_use]
pub fn build_rollback_plan_payload_with_target(
    runtime: &str,
    db: &str,
    region: &str,
    edition: &str,
    resource_group: Option<&str>,
) -> Value {
    build_rollback_plan_payload_with_target_and_app(runtime, db, region, edition, resource_group, None)
}

#[must_use]
pub fn build_rollback_plan_payload_with_target_and_app(
    runtime: &str,
    db: &str,
    region: &str,
    edition: &str,
    resource_group: Option<&str>,
    console_app_name: Option<&str>,
) -> Value {
    let rg_opt = resource_group.map(str::trim).filter(|s| !s.is_empty());
    let ca_name = console_app_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ca-fdai-console-v1");
    let inspect_rg_cmd = match rg_opt {
        Some(rg) => format!("az group show -n {rg} -o table"),
        None => format!(
            "az group list --query \"[?location=='{region}' && starts_with(name, 'rg-fdai')]\" -o table"
        ),
    };
    let rollback_cmd = if runtime == "container-apps" {
        match rg_opt {
            Some(rg) => format!("az containerapp revision list -g {rg} -n {ca_name} -o table"),
            None => format!("az containerapp revision list -g <rg> -n {ca_name} -o table"),
        }
    } else {
        String::from("kubectl -n fdai rollout history deployment/fdai-console-v1")
    };
    json!({
        "schema_version": "fdai.bootstrap-rollback-plan.v1",
        "destructive_auto_delete": false,
        "runtime_platform": runtime,
        "database_placement": db,
        "region": region,
        "resource_group": rg_opt,
        "edition": edition,
        "steps": [
            {
                "step": 1,
                "title": "Inspect retained Azure resource group state",
                "title_ko": "보존된 Azure 리소스 그룹 상태 점검",
                "command": inspect_rg_cmd,
            },
            {
                "step": 2,
                "title": "Verify no active Terraform state lock remains",
                "title_ko": "잔여 Terraform 상태 잠금 해제 여부 확인",
                "command": "az storage blob list --container-name tfstate --query \"[].{name:name,lease:properties.lease.status}\" -o table",
            },
            {
                "step": 3,
                "title": "Roll back Container App / AKS revision without deleting PostgreSQL data",
                "title_ko": "PostgreSQL 데이터를 유지한 채 이전 정상 리비전으로 안전 복구",
                "command": rollback_cmd,
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub_state::{ActiveEntraSession, LifecycleHubState};

    #[test]
    fn argv_builder_enforces_2x2_matrix_without_shell() {
        let aca_managed =
            build_deploy_console_argv("container-apps", "postgres-flex", "westus3", true).unwrap();
        assert_eq!(
            aca_managed,
            vec![
                "--runtime",
                "aca",
                "--database",
                "managed",
                "--region",
                "westus3",
                "--dry-run"
            ]
        );
        let aks_self =
            build_deploy_console_argv("aks", "postgres-aks", "koreacentral", false).unwrap();
        assert_eq!(
            aks_self,
            vec![
                "--runtime",
                "aks",
                "--database",
                "self-hosted",
                "--region",
                "koreacentral"
            ]
        );
        assert!(build_deploy_console_argv("aks", "postgres-aca", "westus3", true).is_err());
        assert!(build_deploy_console_argv("aca", "postgres-aks", "westus3", true).is_err());
        assert!(build_deploy_console_argv("aca", "managed", "westus3;id", true).is_err());
    }

    #[test]
    fn redaction_and_console_url_extraction_fail_closed() {
        let redacted = redact_log_secrets(
            "Authorization: Bearer eyJsecret123 PGPASSWORD=supersecret AccountKey=abc123 postgresql://user:pw@host/db {\"accessToken\":\"jwt999\"} https://acct.blob.core.windows.net/c/f?sv=2022&sig=sastoken123",
        );
        assert!(!redacted.contains("eyJsecret123"));
        assert!(!redacted.contains("supersecret"));
        assert!(!redacted.contains("abc123"));
        assert!(!redacted.contains("user:pw"));
        assert!(!redacted.contains("jwt999"));
        assert!(!redacted.contains("sastoken123"));
        assert!(redacted.contains("[REDACTED]"));

        assert_eq!(
            extract_verified_console_url(
                "[deploy-console-azure] READY (ACA, db=managed): https://console.msfdai.com (default=https://x.azurecontainerapps.io, region=westus3)"
            )
            .as_deref(),
            Some("https://console.msfdai.com")
        );
        assert_eq!(
            extract_verified_console_url("READY: http://insecure.example.com"),
            None
        );
        assert_eq!(
            extract_verified_console_url("INFO: https://not-ready.example.com"),
            None
        );
    }

    #[tokio::test]
    async fn run_exec_spec_executes_bounded_script_and_sanitizes_output() {
        let dir = std::env::temp_dir().join(format!("fdai_boot_exec_test_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("mock-deploy.sh");
        fs::write(
            &script,
            "#!/bin/sh\nif [ \"$1\" = --fixture-enroll ]; then cat; printf '\\n'; fi\necho \"PGPASSWORD=leak-me\"\necho \"[deploy-console-azure] READY (ACA, db=managed): https://console.example.com (region=westus3)\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let spec = ExecCommandSpec {
            script_path: script.clone(),
            argv: vec![String::from("--dry-run")],
            dry_run: true,
            asset_root: None,
        };
        let (code, log, err) = run_exec_spec(&spec, 15).await;
        assert_eq!(code, 0);
        assert!(err.is_none());
        assert!(!log.contains("leak-me"));
        assert_eq!(
            extract_verified_console_url(&log).as_deref(),
            Some("https://console.example.com")
        );
        let candidate = String::from("ABCD-EFGH-JKLM-NPQR");
        let (code, _, error) = run_exec_spec_with_serial(&spec, 15, Some(candidate.clone())).await;
        assert_ne!(code, 0);
        assert_eq!(error.as_deref(), Some("enrollment_requires_live"));
        let live_spec = ExecCommandSpec {
            argv: vec![String::from("--fixture-enroll")],
            dry_run: false,
            ..spec
        };
        let (code, log, error) = run_exec_spec_with_serial(&live_spec, 15, Some(candidate.clone())).await;
        assert_eq!(code, 0);
        assert!(error.is_none());
        assert!(log.contains("[redacted]"));
        assert!(!log.contains(&candidate));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_bootstrap_failure_maps_actionable_remediation_categories() {
        assert_eq!(
            classify_bootstrap_failure("ERROR: SkuNotAvailable in koreacentral").category,
            "quota_or_sku_unavailable"
        );
        assert_eq!(
            classify_bootstrap_failure("UNAUTHORIZED: authentication required pulling from ACR").category,
            "acr_pull_rbac_propagation"
        );
        assert_eq!(
            classify_bootstrap_failure("AuthorizationFailed: forbidden").category,
            "rbac_denied"
        );
        assert_eq!(
            classify_bootstrap_failure("FATAL: password authentication failed for user fdaiadmin").category,
            "database_migration_or_auth"
        );
        assert_eq!(
            classify_bootstrap_failure(
                "[deploy-console-azure] RBAC verified: uami-console holds AcrPull on /subscriptions/sub-1\nERROR: Bad Request: Invalid parameter"
            )
            .category,
            "deployment_error"
        );
        let rbac_write_err = classify_bootstrap_failure(
            "ERROR: Current Azure identity lacks Microsoft.Authorization/roleAssignments/write (uami -> AcrPull): AuthorizationFailed\n\
             --- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rbac_admin) ---\n\
             az role assignment create --assignee-object-id \"111\" --role \"AcrPull\" --scope \"/subscriptions/s/acr\"\n\
             --- FDAI_PRIVILEGED_HANDOFF_END ---"
        );
        assert_eq!(rbac_write_err.category, "rbac_role_assignment_denied");
        assert!(!rbac_write_err.retryable);
        assert!(rbac_write_err.handoff_commands.as_deref().unwrap().contains("az role assignment create"));

        let entra_err = classify_bootstrap_failure(
            "ERROR: Entra ID app registration failed: Authorization_RequestDenied: Insufficient privileges\n\
             --- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---\n\
             APP_ID=$(az ad app create --display-name \"fdai-app\" --query appId -o tsv)\n\
             --- FDAI_PRIVILEGED_HANDOFF_END ---"
        );
        assert_eq!(entra_err.category, "entra_app_permission_denied");
        assert!(!entra_err.retryable);
        assert!(entra_err.handoff_commands.as_deref().unwrap().contains("az ad app create"));
        assert!(classify_bootstrap_failure("HTTP 429 Too Many Requests").retryable);

        let policy_err = classify_bootstrap_failure(
            "\x1b[31mERROR: (RequestDisallowedByPolicy) Resource 'acrfdai' was disallowed by policy. Policy identifiers: '[{\"policyAssignment\":{\"name\":\"deny-public-acr\"},\"policyDefinition\":{\"name\":\"Deny public network access\"}}]'\x1b[0m\n\
             Forbidden by subscription policy"
        );
        assert_eq!(policy_err.category, "azure_policy_denied");
        assert!(policy_err.retryable);
        assert_eq!(policy_err.recommended_network_mode.as_deref(), Some("private-backends"));
        assert!(!policy_err.is_handoff);
        assert!(policy_err.remediation_ko.contains("Azure Policy"));
        let policy_detail = policy_err.error_detail.as_deref().unwrap_or("");
        assert!(policy_detail.contains("RequestDisallowedByPolicy"));
        assert!(policy_detail.contains("deny-public-acr"));
        assert!(!policy_detail.contains('\x1b'));

        let rbac_detail_err = classify_bootstrap_failure(
            "AuthorizationFailed: The client 'ops@example.com' does not have authorization to perform action 'Microsoft.Resources/subscriptions/resourceGroups/write' over scope '/subscriptions/00000000-1111-2222-3333-444444444444/resourceGroups/rg-prod' Authorization: Bearer eyJtopsecret"
        );
        assert_eq!(rbac_detail_err.category, "rbac_denied");
        let rbac_detail = rbac_detail_err.error_detail.as_deref().unwrap_or("");
        assert!(rbac_detail.contains("Microsoft.Resources/subscriptions/resourceGroups/write"));
        assert!(rbac_detail.contains("rg-prod"));
        assert!(!rbac_detail.contains("eyJtopsecret"));
    }

    #[tokio::test]
    async fn setup_syncs_entra_session_decline_clears_request_id_and_session_route_ok() {
        use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
        use fdai_http_runtime::hyper::body::Bytes;
        use fdai_http_runtime::hyper::Request as HyperRequest;
        use fdai_http_runtime::hyper_util::client::legacy::Client;
        use fdai_http_runtime::hyper_util::rt::TokioExecutor;

        let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
        if let Ok(mut g) = hub.entra_session.write() {
            *g = Some(ActiveEntraSession {
                principal: String::from("operator@example.com"),
                display_name: String::from("Operator"),
                tenant_id: String::from("11111111-1111-1111-1111-111111111111"),
                auth_method: String::from("entra-workstation"),
                signed_in_at: String::from("2026-12-06T00:00:00Z"),
            });
        }
        let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, crate::hub_bootstrap::BootstrapDefaults::public_network());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
        let send = |method: &'static str, path: &'static str, csrf: Option<String>, body: Option<String>| {
            let c = client.clone();
            async move {
                let mut b = HyperRequest::builder().method(method).uri(format!("http://127.0.0.1:{port}{path}"));
                if body.is_some() { b = b.header("content-type", "application/json"); }
                if let Some(tok) = csrf { b = b.header("x-fdai-csrf", tok); }
                let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
                let resp = c.request(req).await.unwrap();
                let status = resp.status();
                let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
                (status, serde_json::from_slice::<Value>(&bytes).unwrap_or_default())
            }
        };

        let (st_code, st_json) = send("GET", "/setup/api/status", None, None).await;
        assert_eq!(st_code.as_u16(), 200);
        assert_eq!(st_json["entra_session"]["principal"], "operator@example.com");
        assert_eq!(st_json["telemetry"]["operator_user"], "operator@example.com");
        let csrf = st_json["csrf_token"].as_str().unwrap().to_string();

        let (sess_code, sess_json) = send("POST", "/setup/api/session", None, Some(r#"{"token":"local"}"#.to_string())).await;
        assert_eq!(sess_code.as_u16(), 200);
        assert_eq!(sess_json["authenticated"], true);

        let (inst_code, inst_json) = send(
            "POST", "/setup/api/actions", Some(csrf.clone()),
            Some(r#"{"action":"install","payload":{"runtime_platform":"aks","database_placement":"postgres-flex","region":"westus3"}}"#.to_string()),
        ).await;
        assert_eq!(inst_code.as_u16(), 200);
        let req_id = inst_json["request_id"].as_str().unwrap();
        let rev_id = inst_json["review"]["id"].as_str().unwrap();
        let digest = inst_json["review"]["digest"].as_str().unwrap();
        let (dec_code, dec_json) = send(
            "POST", "/setup/api/decisions", Some(csrf.clone()),
            Some(format!(r#"{{"approved":false,"request_id":"{req_id}","review_id":"{rev_id}","digest":"{digest}","confirmation":""}}"#)),
        ).await;
        assert_eq!(dec_code.as_u16(), 200);
        assert_eq!(dec_json["phase"], "idle");
        assert!(dec_json["request_id"].is_null());

        let (insp_code, insp_json) = send("POST", "/setup/api/actions", Some(csrf.clone()), Some(r#"{"action":"inspect","payload":{}}"#.to_string())).await;
        assert_eq!(insp_code.as_u16(), 200);
        assert!(insp_json["message"].as_str().unwrap_or("").contains("Inspected bootstrap session"));
        let (res_code, res_json) = send("POST", "/setup/api/actions", Some(csrf), Some(r#"{"action":"resume","payload":{}}"#.to_string())).await;
        assert_eq!(res_code.as_u16(), 200);
        assert_eq!(res_json["phase"], "idle");
        assert!(res_json["request_id"].is_null());

        // Logout clears synced /setup operator state cleanly
        let (lo_code, _) = send("POST", "/auth/entra/logout", None, None).await;
        assert_eq!(lo_code.as_u16(), 200);
        let (_, st_after_lo) = send("GET", "/setup/api/status", None, None).await;
        assert!(st_after_lo["entra_session"].is_null());
        assert!(st_after_lo["accounts"].as_array().is_some_and(Vec::is_empty));

        // Device-code prompt extraction parses Azure CLI stderr cleanly
        assert_eq!(
            parse_device_code_prompt("To sign in, use a web browser to open the page https://microsoft.com/devicelogin and enter the code AB12CD34 to authenticate.").as_deref(),
            Some("Device code sign-in: open https://microsoft.com/devicelogin and enter code AB12CD34 to authenticate.")
        );
        srv.abort();
    }

    #[test]
    fn drifted_local_script_does_not_match_embedded() {
        let dir = std::env::temp_dir().join(format!("fdai-drift-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let stale = dir.join("deploy-console-azure.sh");
        fs::write(&stale, "#!/usr/bin/env bash\necho stale-old-script\n").unwrap();
        assert!(!local_script_matches_embedded(&stale, EMBEDDED_DEPLOY_SCRIPT));
        let _ = fs::remove_dir_all(&dir);
    }
}
