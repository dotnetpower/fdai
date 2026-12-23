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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecCommandSpec {
    pub script_path: PathBuf,
    pub argv: Vec<String>,
    pub dry_run: bool,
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

pub(crate) const EMBEDDED_DEPLOY_SCRIPT: &str =
    include_str!("../../../scripts/deployment/azure/deploy-console-azure.sh");
pub(crate) const EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT: &str =
    include_str!("../../../scripts/deployment/azure/deploy-lifecycle-hub-azure.sh");

fn materialize_embedded_script(
    filename: &str,
    content: &str,
    extra_files: &[(&str, &str)],
) -> Result<PathBuf, &'static str> {
    let dir = std::env::temp_dir().join(format!("fdai-hub-bootstrap-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|_| "deploy_script_materialize_failed")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    let script_path = dir.join(filename);
    fs::write(&script_path, content).map_err(|_| "deploy_script_materialize_failed")?;
    for (extra_name, extra_content) in extra_files {
        fs::write(dir.join(extra_name), extra_content)
            .map_err(|_| "deploy_script_materialize_failed")?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700));
    }
    validate_script_file(&script_path)
}

fn materialize_embedded_deploy_script() -> Result<PathBuf, &'static str> {
    materialize_embedded_script(
        "deploy-console-azure.sh",
        EMBEDDED_DEPLOY_SCRIPT,
        &[(
            "console-installation-licensing.sh",
            include_str!("../../../scripts/deployment/azure/console-installation-licensing.sh"),
        )],
    )
}

fn materialize_embedded_lifecycle_hub_deploy_script() -> Result<PathBuf, &'static str> {
    materialize_embedded_script(
        "deploy-lifecycle-hub-azure.sh",
        EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT,
        &[],
    )
}

fn local_script_matches_embedded(path: &Path, embedded: &str) -> bool {
    fs::read_to_string(path)
        .map(|content| content == embedded)
        .unwrap_or(false)
}

fn use_local_scripts_override() -> bool {
    std::env::var("FDAI_BOOTSTRAP_USE_LOCAL_SCRIPTS")
        .ok()
        .as_deref()
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

fn resolve_script_with_embedded_fallback(
    explicit_env_var: &str,
    candidates: &[&str],
    embedded: &str,
    materialize: fn() -> Result<PathBuf, &'static str>,
) -> Result<PathBuf, &'static str> {
    if let Ok(explicit) = std::env::var(explicit_env_var) {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return validate_script_file(&PathBuf::from(trimmed));
        }
    }
    let allow_drifted_local = use_local_scripts_override();
    for c in candidates {
        if let Ok(valid) = validate_script_file(&PathBuf::from(c)) {
            if allow_drifted_local || local_script_matches_embedded(&valid, embedded) {
                return Ok(valid);
            }
        }
    }
    materialize()
}

pub fn resolve_lifecycle_hub_deploy_script_path() -> Result<PathBuf, &'static str> {
    resolve_script_with_embedded_fallback(
        "FDAI_BOOTSTRAP_LIFECYCLE_HUB_DEPLOY_SCRIPT",
        &[
            "scripts/deployment/azure/deploy-lifecycle-hub-azure.sh",
            "../scripts/deployment/azure/deploy-lifecycle-hub-azure.sh",
            "../../scripts/deployment/azure/deploy-lifecycle-hub-azure.sh",
        ],
        EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT,
        materialize_embedded_lifecycle_hub_deploy_script,
    )
}

pub fn resolve_deploy_script_path() -> Result<PathBuf, &'static str> {
    resolve_script_with_embedded_fallback(
        "FDAI_BOOTSTRAP_DEPLOY_SCRIPT",
        &[
            "scripts/deployment/azure/deploy-console-azure.sh",
            "../scripts/deployment/azure/deploy-console-azure.sh",
            "../../scripts/deployment/azure/deploy-console-azure.sh",
        ],
        EMBEDDED_DEPLOY_SCRIPT,
        materialize_embedded_deploy_script,
    )
}

fn validate_script_file(path: &Path) -> Result<PathBuf, &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "deploy_script_not_found")?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("deploy_script_must_be_regular_file");
    }
    let canonical = fs::canonicalize(path).map_err(|_| "deploy_script_not_found")?;
    Ok(canonical)
}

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

fn is_primary_error_line(lower: &str) -> bool {
    if lower.contains("rbac verified:") {
        return false;
    }
    lower.contains("requestdisallowedbypolicy")
        || lower.contains("disallowedbypolicy")
        || lower.contains("policyviolation")
        || lower.contains("policy identifiers")
        || lower.contains("disallowed by policy")
        || lower.contains("policyassignment")
        || lower.contains("policydefinition")
        || lower.contains("authorizationfailed")
        || lower.contains("authorization_requestdenied")
        || lower.contains("does not have authorization to perform action")
        || lower.contains("microsoft.authorization/roleassignments/write")
        || lower.contains("insufficient privileges")
        || lower.contains("forbidden")
        || lower.contains("skunotavailable")
        || lower.contains("quotaexceeded")
        || lower.contains("quota exceeded")
        || lower.contains("operation results in exceeding quota")
        || lower.contains("exceeding approved")
        || lower.contains("insufficient quota")
        || lower.contains("publicipcountlimitreached")
        || lower.contains("the managed environment operation failed")
        || (lower.starts_with("error:") && !lower.contains("creation skipped"))
        || lower.contains("password authentication failed")
        || lower.contains("aadsts")
}

fn is_error_context_line(lower: &str) -> bool {
    lower.starts_with("message:")
        || lower.starts_with("code:")
        || lower.starts_with("target:")
        || lower.starts_with("policy")
        || lower.starts_with("additionalinfo")
        || lower.starts_with("\"message\":")
        || lower.starts_with("\"code\":")
        || lower.starts_with("\"name\":")
        || lower.starts_with("\"displayname\":")
        || lower.contains("does not have authorization")
        || lower.contains("over scope")
        || lower.contains("policyassignment")
        || lower.contains("policydefinition")
        || lower.contains("policy identifiers")
        || lower.contains("action '")
}

fn extract_error_detail(log_text: &str) -> Option<String> {
    const BEGIN_PREFIX: &str = "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (";
    const END_MARKER: &str = "--- FDAI_PRIVILEGED_HANDOFF_END ---";
    const MAX_LINES: usize = 4;

    let cleaned = strip_ansi_escapes(&redact_log_secrets(log_text));
    let mut in_handoff = false;
    let mut lines: Vec<&str> = Vec::new();
    for line in cleaned.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with(BEGIN_PREFIX) {
            in_handoff = true;
            continue;
        }
        if trimmed == END_MARKER || trimmed.starts_with("--- FDAI_PRIVILEGED_HANDOFF_END (") {
            in_handoff = false;
            continue;
        }
        if in_handoff || trimmed.is_empty() {
            continue;
        }
        lines.push(trimmed);
    }

    let mut picked: Vec<String> = Vec::new();
    let mut follow_left = 0usize;
    for line in &lines {
        let lower = line.to_ascii_lowercase();
        let take = if is_primary_error_line(&lower) {
            follow_left = 2;
            true
        } else if follow_left > 0 && is_error_context_line(&lower) {
            follow_left -= 1;
            true
        } else {
            follow_left = 0;
            false
        };
        if take && !picked.iter().any(|p| p == *line) {
            picked.push((*line).to_string());
            if picked.len() >= MAX_LINES {
                break;
            }
        }
    }
    if picked.is_empty() {
        for line in lines.iter().rev() {
            let lower = line.to_ascii_lowercase();
            if !lower.contains("rbac verified:")
                && (lower.starts_with("error:")
                    || lower.contains("failed:")
                    || lower.contains("denied"))
                && !picked.iter().any(|p| p == *line)
            {
                picked.push((*line).to_string());
                if picked.len() >= 2 {
                    break;
                }
            }
        }
        picked.reverse();
    }
    if picked.is_empty() {
        return None;
    }
    Some(truncate_head_utf8(&picked.join("\n"), MAX_ERROR_DETAIL_BYTES))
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

    if lower.contains("exceeded bounded wall-clock timeout") || lower.contains("executor_timeout") {
        return simple_failure(
            "executor_timeout",
            true,
            "Deployment exceeded bounded timeout. Inspect retained Azure resource group state and resume safely.",
            "배포 제한 시간을 초과했습니다. 보존된 Azure 리소스 그룹 상태를 확인한 뒤 안전하게 재개하세요.",
            error_detail,
            None,
        );
    }
    if lower.contains("requestdisallowedbypolicy")
        || lower.contains("disallowedbypolicy")
        || lower.contains("policyviolation")
    {
        return crate::hub_bootstrap_tags::classify_policy_denial(log_text, error_detail);
    }
    let error_lower = error_detail.as_deref().unwrap_or("").to_ascii_lowercase();
    let has_quota_error = lower.contains("skunotavailable")
        || lower.contains("quotaexceeded")
        || lower.contains("quota exceeded")
        || lower.contains("operation results in exceeding quota")
        || lower.contains("exceeding approved")
        || lower.contains("insufficient quota")
        || lower.contains("publicipcountlimitreached")
        || lower.contains("failed to provision postgresql flexible server")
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
    if handoff_tag == "entra_app_admin"
        || lower.contains("authorization_requestdenied")
        || lower.contains("insufficient privileges")
    {
        return FailureClassification {
            category: String::from("entra_app_permission_denied"),
            retryable: false,
            is_handoff: true,
            remediation: String::from("Deployment paused at the Microsoft Entra ID app registration checkpoint. Have an Entra Application Administrator or Cloud Application Administrator run the commands below once (or enter a pre-provisioned Entra App ID in Step 2), click Verify Handoff, then click Resume."),
            remediation_ko: String::from("배포가 Microsoft Entra ID 앱 등록 체크포인트에서 일시 중지되었습니다. Entra 앱 관리자(Cloud Application Administrator 등) 계정으로 아래 명령을 1회 실행하거나 2단계에 기존 Entra App ID를 입력한 뒤 '권한 반영 확인' → '작업 재개'를 누르세요."),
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
    if lower.contains("authorizationfailed") || lower.contains("forbidden") {
        return simple_failure(
            "rbac_denied",
            false,
            "Signed-in Azure identity lacks permissions for the failed action/scope (see error detail below). For RG-scoped Contributor deployments, ensure the target resource group already exists; for Entra app registration or RBAC delegation, use the appropriate admin role.",
            "로그인된 Azure 계정에 실패한 액션/스코프의 권한이 부족합니다(아래 오류 원문 참고). RG 범위 Contributor 배포인 경우 대상 리소스 그룹이 미리 생성되어 있어야 하며, Entra 앱 등록이나 RBAC 역할 할당은 해당 관리자 권한이 필요합니다.",
            error_detail,
            handoff_cmds,
        );
    }
    let has_acr_pull_error = lower.contains("unauthorized: authentication required")
        || lower.contains("imagepullbackoff")
        || lower.contains("errimagepull")
        || lower.contains("failed to pull image")
        || lower.contains("unable to pull image")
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
    if lower.contains("az login") || lower.contains("aadsts") || lower.contains("token has expired") {
        return simple_failure(
            "azure_auth_expired",
            true,
            "Azure CLI authentication expired. Re-authenticate with `az login` and refresh subscriptions.",
            "Azure CLI 인증 세션이 만료되었습니다. `az login`으로 다시 로그인한 뒤 구독을 새로고침하세요.",
            error_detail,
            None,
        );
    }
    if let Some((cat, rem_en, rem_ko)) = stages::classify_pending_delete_failure(&lower) {
        return simple_failure(cat, true, rem_en, rem_ko, error_detail, None);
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
    if let Some((cat, rem_en, rem_ko)) = stages::classify_db_readiness_or_migration_failure(&lower) {
        return simple_failure(cat, true, rem_en, rem_ko, error_detail, None);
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
        || lower.contains("shorthand syntax error")
        || lower.contains("failed to parse '--")
    {
        return simple_failure(
            "azure_cli_argument_error",
            false,
            "Azure CLI rejected an unsupported command argument (see error detail below). Update the deployment script or Azure CLI version and retry.",
            "Azure CLI가 지원하지 않는 명령 인자를 거부했습니다(아래 오류 원문 참고). 배포 스크립트 또는 Azure CLI 버전을 확인한 뒤 다시 시도하세요.",
            error_detail,
            None,
        );
    }
    if let Some(net_diag) = crate::hub_bootstrap_permissions::classify_private_network_handoff(
        handoff_tag, error_detail.clone(), handoff_cmds.clone(),
    ) {
        return net_diag;
    }
    if let Some((cat, rem_en, rem_ko)) = stages::classify_aca_managed_env_network_failure(&lower) {
        return simple_failure(cat, true, rem_en, rem_ko, error_detail, None);
    }
    if lower.contains("privateendpoint")
        || lower.contains("private-endpoint")
        || lower.contains("privatedns")
        || lower.contains("private-dns")
        || lower.contains("privatelink.")
        || lower.contains("internal-only")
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
    if lower.contains("stencil-profile") || lower.contains("invalid stencil") {
        return simple_failure(
            "stencil_profile_invalid",
            false,
            "Stencil profile JSON failed schema validation. Validate it with `fdai-console-v1 --validate-stencil` first.",
            "Stencil 프로필 JSON 검증에 실패했습니다. `fdai-console-v1 --validate-stencil`로 먼저 확인하세요.",
            error_detail,
            None,
        );
    }
    if lower.contains("429") || lower.contains("too many requests") || lower.contains("temporarily unavailable") || lower.contains("timed out") {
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
        "Inspect the redacted execution log tail and rollback checklist before retrying.",
        "마스킹된 실행 로그와 롤백 체크리스트를 점검한 뒤 재시도하세요.",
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

/// Writes an uploaded Stencil profile JSON into an isolated `0600` temp file for the deploy script.
pub fn write_ephemeral_stencil_profile_file(
    job_id: &str,
    raw_json: &str,
) -> Result<PathBuf, &'static str> {
    if raw_json.is_empty() || raw_json.len() > 256 * 1024 {
        return Err("stencil_profile_invalid_size");
    }
    let clean_job: String = job_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(32)
        .collect();
    let path = std::env::temp_dir().join(format!(
        "fdai-bootstrap-stencil-{}-{}.json",
        std::process::id(),
        clean_job
    ));
    fs::write(&path, raw_json.as_bytes()).map_err(|_| "stencil_profile_tmp_write_failed")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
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
        console_allowed_cidrs: None, console_entra_app_id: None, console_owner_id: None,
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
    let script_path = resolve_deploy_script_path()?;
    Ok(ExecCommandSpec {
        script_path,
        argv,
        dry_run,
    })
}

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

    let script_path = resolve_lifecycle_hub_deploy_script_path()?;
    Ok(ExecCommandSpec {
        script_path,
        argv,
        dry_run,
    })
}

fn is_sensitive_key(key_lower: &str) -> bool {
    key_lower.contains("password")
        || key_lower.contains("secret")
        || key_lower.contains("token")
        || key_lower.contains("accountkey")
        || key_lower.contains("apikey")
        || key_lower.contains("api_key")
        || key_lower.contains("client_secret")
        || key_lower.contains("clientsecret")
        || (key_lower.contains("authorization")
            && !key_lower.contains("authorizationfailed")
            && !key_lower.contains("authorization_requestdenied")
            && !key_lower.contains("authorizationerror"))
}

#[must_use]
pub fn redact_log_secrets(raw: &str) -> String {
    let normalized = stages::normalize_terminal_output(raw);
    let mut out_lines = Vec::new();
    for line in normalized.lines() {
        let mut sanitized = String::with_capacity(line.len());
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let mut i = 0usize;
        while i < tokens.len() {
            if i > 0 {
                sanitized.push(' ');
            }
            let tok = tokens[i];
            let lower = tok.to_ascii_lowercase();
            if lower == "bearer" && i + 1 < tokens.len() {
                sanitized.push_str("Bearer [REDACTED]");
                i += 2;
                continue;
            }
            if lower.contains("sig=") && (lower.starts_with("http://") || lower.starts_with("https://")) {
                if let Some(q_idx) = tok.find('?') {
                    sanitized.push_str(&tok[..q_idx]);
                    sanitized.push_str("?[REDACTED]");
                } else {
                    sanitized.push_str("[REDACTED]");
                }
                i += 1;
                continue;
            }
            if let Some(eq_idx) = tok.find('=') {
                let key_lower = tok[..eq_idx].to_ascii_lowercase();
                if is_sensitive_key(&key_lower) {
                    sanitized.push_str(&tok[..=eq_idx]);
                    sanitized.push_str("[REDACTED]");
                    i += 1;
                    continue;
                }
            }
            if let Some(col_idx) = tok.find(':') {
                let key_lower = tok[..col_idx]
                    .trim_matches(|c: char| matches!(c, '"' | '\'' | '{' | ','))
                    .to_ascii_lowercase();
                if is_sensitive_key(&key_lower) {
                    if col_idx + 1 < tok.len() {
                        sanitized.push_str(&tok[..=col_idx]);
                        sanitized.push_str("\"[REDACTED]\"");
                        i += 1;
                    } else if i + 1 < tokens.len() {
                        let next_lower = tokens[i + 1].to_ascii_lowercase();
                        if matches!(next_lower.as_str(), "bearer" | "basic" | "token")
                            && i + 2 < tokens.len()
                        {
                            sanitized.push_str(tok);
                            sanitized.push(' ');
                            sanitized.push_str(tokens[i + 1]);
                            sanitized.push_str(" [REDACTED]");
                            i += 3;
                        } else {
                            sanitized.push_str(tok);
                            sanitized.push_str(" [REDACTED]");
                            i += 2;
                        }
                    } else {
                        sanitized.push_str(tok);
                        i += 1;
                    }
                    continue;
                }
            }
            if lower.starts_with("postgres://") || lower.starts_with("postgresql://") {
                sanitized.push_str("postgresql://[REDACTED]");
                i += 1;
                continue;
            }
            sanitized.push_str(tok);
            i += 1;
        }
        out_lines.push(sanitized);
    }
    let joined = out_lines.join("\n");
    truncate_tail_utf8(&joined, MAX_EXEC_LOG_TAIL_BYTES)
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

#[must_use]
pub fn extract_verified_console_url(output: &str) -> Option<String> {
    for line in output.lines().rev() {
        if !line.contains("READY") {
            continue;
        }
        for tok in line.split_whitespace() {
            let trimmed = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '"' | '\''));
            if let Some(rest) = trimmed.strip_prefix("https://") {
                let host = rest.split('/').next().unwrap_or("");
                let valid = !host.is_empty()
                    && !trimmed.contains("..")
                    && trimmed.len() <= 256
                    && trimmed.bytes().all(|b| {
                        b.is_ascii_alphanumeric()
                            || matches!(b, b':' | b'/' | b'.' | b'-' | b'_' | b'[' | b']')
                    });
                if valid {
                    return Some(trimmed.trim_end_matches('/').to_string());
                }
            }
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
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let target = PathBuf::from(home).join(".azure/azureProfile.json");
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
                        let matches_pref = preferred_tenant
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .is_none_or(|t| tid.eq_ignore_ascii_case(t));
                        if matches_pref {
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
        assert!(!policy_err.retryable);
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
        use crate::hub_routes::build_lifecycle_hub_router_with_state;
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
        let app = build_lifecycle_hub_router_with_state(hub);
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
