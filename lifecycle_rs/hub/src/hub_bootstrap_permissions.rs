//! Live Azure RBAC, Entra ID app-registration, Resource Provider permission probing
//! and post-handoff verification for split-privilege customer installations.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

use crate::hub_state::{format_unix_rfc3339, now_unix_secs};

const PERMISSION_PROBE_TIMEOUT_SECS: u64 = 10;

/// Core Azure Resource Providers required across ACA/AKS + PostgreSQL + ACR + Networking + Observability.
pub const REQUIRED_RESOURCE_PROVIDERS: &[&str] = &[
    "Microsoft.App",
    "Microsoft.ContainerRegistry",
    "Microsoft.ContainerService",
    "Microsoft.DBforPostgreSQL",
    "Microsoft.ManagedIdentity",
    "Microsoft.Network",
    "Microsoft.OperationalInsights",
    "Microsoft.Storage",
    "Microsoft.KeyVault",
    "Microsoft.Insights",
    "Microsoft.CognitiveServices",
    "Microsoft.Authorization",
];

/// Azure Resource Providers required for FDAI live runtime discovery & posture collectors (C6).
/// Evaluated separately from deployment blockers so operators get proactive Admin Handoff CLI
/// before first discovery without blocking initial console installation.
pub const RUNTIME_DISCOVERY_RESOURCE_PROVIDERS: &[&str] = &[
    "Microsoft.ResourceGraph",
    "Microsoft.PolicyInsights",
    "Microsoft.Security",
    "Microsoft.CostManagement",
    "Microsoft.ResourceHealth",
    "Microsoft.RecoveryServices",
    "Microsoft.Insights",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzurePermissionsProbe {
    pub checked_at: String,
    pub subscription_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_user: Option<String>,
    /// `"subscription"` | `"resource_group"` (when RG-scoped Contributor is detected).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_scope: Option<String>,
    /// Effective target resource group probed when subscription-level write access is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probed_resource_group: Option<String>,
    /// Existing resource groups in the subscription where the signed-in user holds write permissions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writable_resource_groups: Vec<String>,
    /// True when the signed-in identity can run `az provider register` at subscription scope.
    #[serde(default)]
    pub can_register_providers: bool,
    /// Target matrix key (`runtime|db|network`) used to evaluate required Resource Providers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probed_matrix_key: Option<String>,
    /// `"verified"` | `"missing"` | `"unknown"`
    pub subscription_role: String,
    /// `"verified"` | `"handoff_required"` | `"unknown"`
    pub rbac_delegation: String,
    /// `"verified"` | `"handoff_required"` | `"unknown"`
    pub entra_directory: String,
    /// `"verified"` | `"missing"` | `"unknown"`
    pub policy_and_providers: String,
    /// True when the signed-in identity can provision resources (e.g. Subscription or RG-scoped Contributor)
    /// but requires an Azure RBAC Admin, RP Admin, or Entra ID Admin handoff for privileged steps.
    pub split_privilege_mode: bool,
    pub registered_providers: usize,
    pub total_providers: usize,
    pub missing_providers: Vec<String>,
    pub rp_register_commands: Vec<String>,
    /// Runtime discovery Resource Provider readiness (evaluated separately from deploy blockers).
    #[serde(default)]
    pub runtime_discovery_registered_providers: usize,
    #[serde(default)]
    pub runtime_discovery_total_providers: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runtime_discovery_missing_providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runtime_discovery_rp_commands: Vec<String>,
    /// Zero-mutation read-only Azure Policy inspection summary (C9/P7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_inspection: Option<crate::hub_bootstrap_policy_inspector::ReadOnlyPolicyInspection>,
    pub detail: String,
    pub detail_ko: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedRbacAssignment {
    pub assignee_object_id: String,
    pub role: String,
    pub scope: String,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedEntraTarget {
    pub display_name: Option<String>,
    pub app_id: Option<String>,
    pub owner_object_id: Option<String>,
    pub sp_id: Option<String>,
    pub app_role_principal_id: Option<String>,
    pub app_role_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffCheckItem {
    pub label: String,
    pub required: bool,
    pub verified: bool,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffVerificationResult {
    pub checked_at: String,
    pub category: String,
    pub verified: bool,
    pub required_total: usize,
    pub required_verified: usize,
    pub optional_total: usize,
    pub optional_verified: usize,
    pub items: Vec<HandoffCheckItem>,
    pub summary: String,
    pub summary_ko: String,
}

/// Case-insensitive Azure ARM wildcard matcher supporting `*` globs.
#[must_use]
pub fn arm_pattern_matches(pattern: &str, target: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = target.to_ascii_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn permission_entry_allows(entry: &Value, target_action: &str) -> bool {
    let actions = entry
        .get("actions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let not_actions = entry
        .get("notActions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let allowed = actions
        .iter()
        .filter_map(Value::as_str)
        .any(|pat| arm_pattern_matches(pat, target_action));
    if !allowed {
        return false;
    }
    let denied = not_actions
        .iter()
        .filter_map(Value::as_str)
        .any(|pat| arm_pattern_matches(pat, target_action));
    !denied
}

/// Evaluates ARM `/providers/Microsoft.Authorization/permissions` JSON payload.
/// Returns `(can_provision_resources, can_assign_rbac)`.
#[must_use]
pub fn evaluate_arm_permissions_json(json: &Value) -> (bool, bool) {
    let (can_provision, can_assign_rbac, _) = evaluate_arm_permissions_detailed(json);
    (can_provision, can_assign_rbac)
}

/// Evaluates ARM `/providers/Microsoft.Authorization/permissions` JSON payload.
/// Returns `(can_provision_resources, can_assign_rbac, can_register_providers)`.
#[must_use]
pub fn evaluate_arm_permissions_detailed(json: &Value) -> (bool, bool, bool) {
    let entries = json
        .get("value")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let can_provision = entries.iter().any(|entry| {
        permission_entry_allows(entry, "Microsoft.Resources/deployments/write")
            || permission_entry_allows(entry, "Microsoft.ContainerRegistry/registries/write")
    });
    let can_assign_rbac = entries
        .iter()
        .any(|entry| permission_entry_allows(entry, "Microsoft.Authorization/roleAssignments/write"));
    let can_register_providers = entries.iter().any(|entry| {
        permission_entry_allows(
            entry,
            "Microsoft.Resources/subscriptions/providers/register/action",
        ) || permission_entry_allows(entry, "Microsoft.Resources/providers/register/action")
    });
    (can_provision, can_assign_rbac, can_register_providers)
}

/// Evaluates whether the signed-in Entra user can create app registrations.
/// Returns `"verified"`, `"handoff_required"`, or `"unknown"`.
#[must_use]
pub fn evaluate_entra_app_create_permission(
    policy_json: Option<&Value>,
    roles_json: Option<&Value>,
) -> &'static str {
    if let Some(roles) = roles_json.and_then(|v| v.get("value")).and_then(Value::as_array) {
        let has_app_role = roles.iter().filter_map(|r| r.get("displayName").and_then(Value::as_str)).any(|name| {
            let low = name.to_ascii_lowercase();
            low == "application developer"
                || low == "cloud application administrator"
                || low == "application administrator"
                || low == "global administrator"
        });
        if has_app_role {
            return "verified";
        }
    }
    if let Some(allowed) = policy_json
        .and_then(|v| v.get("defaultUserRolePermissions"))
        .and_then(|p| p.get("allowedToCreateApps"))
        .and_then(Value::as_bool)
    {
        return if allowed {
            "verified"
        } else {
            "handoff_required"
        };
    }
    "unknown"
}

/// Returns `true` when an `account_identity_key()` / account user string
/// identifies a VM Managed Identity (`userAssignedIdentity` or `systemAssignedIdentity`).
#[must_use]
pub fn is_managed_identity_user_key(account_user: Option<&str>) -> bool {
    let Some(raw) = account_user.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let prefix = raw.split(':').next().unwrap_or(raw).trim();
    prefix.eq_ignore_ascii_case("userAssignedIdentity")
        || prefix.eq_ignore_ascii_case("systemAssignedIdentity")
}

/// Evaluates Entra app-registration permission with Managed Identity awareness.
/// VM Managed Identities cannot query `/me/memberOf` and rarely hold Graph
/// `Application.ReadWrite.All`, so an unreadable Graph probe resolves to
/// `"handoff_required"` instead of `"unknown"` so split-privilege UI surfaces upfront.
#[must_use]
pub fn evaluate_entra_app_create_permission_for_identity(
    policy_json: Option<&Value>,
    roles_json: Option<&Value>,
    is_managed_identity: bool,
) -> &'static str {
    let base = evaluate_entra_app_create_permission(policy_json, roles_json);
    if base == "unknown" && is_managed_identity {
        "handoff_required"
    } else {
        base
    }
}

/// Returns only the Azure Resource Providers actually required for the selected target matrix.
#[must_use]
pub fn required_resource_providers_for_matrix(
    runtime_platform: &str,
    database_placement: &str,
    network_access_mode: &str,
) -> Vec<&'static str> {
    let mut providers: Vec<&'static str> = vec![
        "Microsoft.ContainerRegistry",
        "Microsoft.ManagedIdentity",
        "Microsoft.OperationalInsights",
        "Microsoft.Authorization",
    ];
    let push_unique = |list: &mut Vec<&'static str>, ns: &'static str| {
        if !list.contains(&ns) {
            list.push(ns);
        }
    };
    if runtime_platform.eq_ignore_ascii_case("aks") {
        push_unique(&mut providers, "Microsoft.ContainerService");
        push_unique(&mut providers, "Microsoft.Network");
    } else {
        push_unique(&mut providers, "Microsoft.App");
        if database_placement.eq_ignore_ascii_case("postgres-aca")
            || database_placement.eq_ignore_ascii_case("self-hosted")
        {
            push_unique(&mut providers, "Microsoft.Storage");
            push_unique(&mut providers, "Microsoft.Network");
        }
    }
    if database_placement.eq_ignore_ascii_case("postgres-flex")
        || database_placement.eq_ignore_ascii_case("managed")
    {
        push_unique(&mut providers, "Microsoft.DBforPostgreSQL");
    }
    if !network_access_mode.eq_ignore_ascii_case("public") {
        push_unique(&mut providers, "Microsoft.Network");
    }
    providers
}

/// Evaluates registered provider namespaces against a specific list of required providers.
#[must_use]
pub fn evaluate_registered_providers_for_list(
    registered_namespaces: &[String],
    required_providers: &[&str],
    subscription_id: &str,
) -> (usize, usize, Vec<String>, Vec<String>) {
    let reg_set: BTreeSet<String> = registered_namespaces
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let mut missing = Vec::new();
    for &req in required_providers {
        if !reg_set.contains(&req.to_ascii_lowercase()) {
            missing.push(req.to_string());
        }
    }
    let total = required_providers.len();
    let registered = total.saturating_sub(missing.len());
    let commands = missing
        .iter()
        .map(|ns| format!("az provider register --namespace {ns} --subscription {subscription_id}"))
        .collect();
    (registered, total, missing, commands)
}

/// Evaluates registered provider namespaces against `REQUIRED_RESOURCE_PROVIDERS`.
#[must_use]
pub fn evaluate_registered_providers(
    registered_namespaces: &[String],
    subscription_id: &str,
) -> (usize, usize, Vec<String>, Vec<String>) {
    evaluate_registered_providers_for_list(
        registered_namespaces,
        REQUIRED_RESOURCE_PROVIDERS,
        subscription_id,
    )
}

#[must_use]
pub fn build_permissions_probe_summary(
    subscription_role: &str,
    rbac_delegation: &str,
    entra_directory: &str,
    missing_providers: &[String],
) -> (bool, String, String) {
    build_permissions_probe_summary_for_scope(
        subscription_role,
        rbac_delegation,
        entra_directory,
        missing_providers,
        None,
        None,
    )
}

#[must_use]
pub fn build_permissions_probe_summary_for_scope(
    subscription_role: &str,
    rbac_delegation: &str,
    entra_directory: &str,
    missing_providers: &[String],
    permission_scope: Option<&str>,
    probed_resource_group: Option<&str>,
) -> (bool, String, String) {
    let is_rg_scoped = permission_scope == Some("resource_group");
    let split_mode = subscription_role == "verified"
        && (is_rg_scoped
            || rbac_delegation == "handoff_required"
            || entra_directory == "handoff_required"
            || !missing_providers.is_empty());
    if subscription_role == "missing" {
        return (
            false,
            String::from("Signed-in account lacks subscription-level provisioning permissions (Contributor or Owner). If you hold RG-scoped Contributor on an existing resource group, enter that resource group in Step 2 and re-run Preflight."),
            String::from("로그인된 계정에 구독 수준 리소스 배포 권한(Contributor 또는 Owner)이 없습니다. 특정 리소스 그룹(RG)에만 Contributor 권한이 있는 경우, 2단계에 기존 리소스 그룹 이름을 입력한 뒤 사전 점검을 다시 실행하세요."),
        );
    }
    if split_mode {
        let mut needed_en = Vec::new();
        let mut needed_ko = Vec::new();
        if rbac_delegation == "handoff_required" {
            needed_en.push("Azure Subscription Owner / User Access Administrator (for UAMI RBAC)");
            needed_ko.push("Azure 구독 Owner / User Access Administrator (UAMI RBAC 할당)");
        }
        if entra_directory == "handoff_required" {
            needed_en.push("Entra Cloud Application Administrator (for Easy Auth app, or provide an existing Entra App ID)");
            needed_ko.push("Entra Cloud Application Administrator (Easy Auth 앱 등록 또는 기존 Entra App ID 입력)");
        }
        if !missing_providers.is_empty() && is_rg_scoped {
            needed_en.push("Azure Subscription Contributor / Owner (to register missing RPs)");
            needed_ko.push("Azure 구독 Contributor / Owner (미등록 RP 등록)");
        }
        let rp_note_en = if missing_providers.is_empty() {
            String::new()
        } else {
            format!(" · {} unregistered RP(s)", missing_providers.len())
        };
        let rp_note_ko = if missing_providers.is_empty() {
            String::new()
        } else {
            format!(" · 미등록 RP {}개", missing_providers.len())
        };
        if is_rg_scoped {
            let rg_label = probed_resource_group.unwrap_or("target RG");
            let handoff_en = if needed_en.is_empty() {
                String::from("privileged subscription steps")
            } else {
                needed_en.join(" and ")
            };
            let handoff_ko = if needed_ko.is_empty() {
                String::from("구독 관리자 권한 단계")
            } else {
                needed_ko.join(" 및 ")
            };
            return (
                true,
                format!(
                    "RG-scoped Contributor verified ({rg_label}): provisioning in this RG is ready; 1-time admin handoff expected for {handoff_en}{rp_note_en}"
                ),
                format!(
                    "RG 범위 Contributor 권한 확인됨 ({rg_label}): 대상 리소스 그룹 배포는 가능하며, 설치 중 {handoff_ko}의 CLI 1회 실행이 필요합니다{rp_note_ko}"
                ),
            );
        }
        if needed_en.is_empty() {
            return (
                false,
                format!(
                    "{} required Azure Resource Provider(s) are not yet registered: {}",
                    missing_providers.len(),
                    missing_providers.join(", ")
                ),
                format!(
                    "필수 Azure 리소스 공급자(RP) {}개가 아직 등록되지 않았습니다: {}",
                    missing_providers.len(),
                    missing_providers.join(", ")
                ),
            );
        }
        return (
            true,
            format!(
                "Split-privilege collaborative install detected: Contributor provisioning is ready; 1-time admin handoff expected for {}{}",
                needed_en.join(" and "),
                rp_note_en
            ),
            format!(
                "분리 권한(협업 설치) 모드 감지됨: 리소스 배포 권한(Contributor)은 준비되었으며, 설치 중 {}의 CLI 1회 실행이 필요합니다{}",
                needed_ko.join(" 및 "),
                rp_note_ko
            ),
        );
    }
    if !missing_providers.is_empty() {
        return (
            false,
            format!(
                "{} required Azure Resource Provider(s) are not yet registered: {}",
                missing_providers.len(),
                missing_providers.join(", ")
            ),
            format!(
                "필수 Azure 리소스 공급자(RP) {}개가 아직 등록되지 않았습니다: {}",
                missing_providers.len(),
                missing_providers.join(", ")
            ),
        );
    }
    if subscription_role == "verified" && rbac_delegation == "verified" {
        return (
            false,
            String::from("Subscription provisioning, UAMI RBAC delegation, and required Resource Providers are verified."),
            String::from("구독 리소스 배포, UAMI RBAC 위임 및 필수 리소스 공급자 권한이 모두 확인되었습니다."),
        );
    }
    (
        false,
        String::from("Live permission probe partially unavailable; required permissions will be verified during deployment."),
        String::from("실시간 권한 조회 일부가 제한되어 배포 단계에서 권한을 확인합니다."),
    )
}

async fn run_az_json(args: &[&str]) -> Option<Value> {
    let mut cmd = Command::new("az");
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let child = cmd.spawn().ok()?;
    let output = tokio::time::timeout(
        Duration::from_secs(PERMISSION_PROBE_TIMEOUT_SECS),
        child.wait_with_output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

fn is_valid_uuid_like(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(i, b)| match i {
        8 | 13 | 18 | 23 => *b == b'-',
        _ => b.is_ascii_hexdigit(),
    })
}

fn is_safe_rg_for_arm_url(rg: &str) -> bool {
    let trimmed = rg.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 90
        && !trimmed.starts_with('-')
        && !trimmed.ends_with('.')
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'(' | b')'))
}

/// Runs a bounded, read-only live probe against Azure ARM & Microsoft Graph for the active subscription.
pub async fn probe_azure_bootstrap_permissions(
    subscription_id: &str,
    account_user: Option<&str>,
) -> Option<AzurePermissionsProbe> {
    probe_azure_bootstrap_permissions_for_target(
        subscription_id,
        account_user,
        None,
        "container-apps",
        "postgres-flex",
        "private-backends",
    )
    .await
}

/// Target-aware live permission probe supporting RG-scoped Contributor and matrix-specific RP checks.
pub async fn probe_azure_bootstrap_permissions_for_target(
    subscription_id: &str,
    account_user: Option<&str>,
    target_resource_group: Option<&str>,
    runtime_platform: &str,
    database_placement: &str,
    network_access_mode: &str,
) -> Option<AzurePermissionsProbe> {
    if cfg!(test)
        || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1")
        || !is_valid_uuid_like(subscription_id)
    {
        return None;
    }
    let perm_url = format!(
        "https://management.azure.com/subscriptions/{subscription_id}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01"
    );
    let arm_args = ["rest", "--method", "get", "--url", &perm_url, "-o", "json"];
    let prov_args = [
        "provider",
        "list",
        "--subscription",
        subscription_id,
        "--query",
        "[?registrationState=='Registered'].namespace",
        "-o",
        "json",
    ];
    let policy_args = [
        "rest",
        "--method",
        "get",
        "--url",
        "https://graph.microsoft.com/v1.0/policies/authorizationPolicy",
        "-o",
        "json",
    ];
    let roles_args = [
        "rest",
        "--method",
        "get",
        "--url",
        "https://graph.microsoft.com/v1.0/me/memberOf/microsoft.graph.directoryRole?$select=displayName",
        "-o",
        "json",
    ];
    let (arm_res, provider_res, policy_res, roles_res) = tokio::join!(
        run_az_json(&arm_args),
        run_az_json(&prov_args),
        run_az_json(&policy_args),
        run_az_json(&roles_args),
    );

    if arm_res.is_none() && provider_res.is_none() && policy_res.is_none() && roles_res.is_none() {
        return None;
    }

    let (mut subscription_role, rbac_delegation, can_register_providers) = match arm_res.as_ref() {
        Some(v) => {
            let (can_prov, can_rbac, can_reg_rp) = evaluate_arm_permissions_detailed(v);
            (
                if can_prov { "verified" } else { "missing" },
                if can_rbac { "verified" } else { "handoff_required" },
                can_reg_rp,
            )
        }
        None => ("unknown", "unknown", false),
    };

    let mut permission_scope: Option<String> = if subscription_role == "verified" {
        Some(String::from("subscription"))
    } else {
        None
    };
    let mut probed_rg_out: Option<String> = None;
    let mut writable_resource_groups: Vec<String> = Vec::new();

    // When subscription-level write permission is absent (RG-scoped Contributor),
    // probe the configured target RG first, and also check up to 5 existing accessible RGs
    // so RG-scoped users see their writable RG immediately instead of a dead-end error.
    if subscription_role != "verified" {
        let target_rg_clean = target_resource_group
            .map(str::trim)
            .filter(|s| is_safe_rg_for_arm_url(s));
        if let Some(rg) = target_rg_clean {
            let rg_perm_url = format!(
                "https://management.azure.com/subscriptions/{subscription_id}/resourceGroups/{rg}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01"
            );
            let rg_args = ["rest", "--method", "get", "--url", &rg_perm_url, "-o", "json"];
            if let Some(rg_json) = run_az_json(&rg_args).await {
                let (can_prov_rg, _) = evaluate_arm_permissions_json(&rg_json);
                if can_prov_rg {
                    subscription_role = "verified";
                    permission_scope = Some(String::from("resource_group"));
                    probed_rg_out = Some(rg.to_string());
                    writable_resource_groups.push(rg.to_string());
                }
            }
        }
        if subscription_role != "verified" {
            let rg_list_args = [
                "group",
                "list",
                "--subscription",
                subscription_id,
                "--query",
                "[].name",
                "-o",
                "json",
            ];
            if let Some(rg_arr) = run_az_json(&rg_list_args).await.and_then(|v| v.as_array().cloned()) {
                for cand in rg_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| is_safe_rg_for_arm_url(s))
                    .filter(|s| target_rg_clean != Some(*s))
                    .take(5)
                {
                    let rg_perm_url = format!(
                        "https://management.azure.com/subscriptions/{subscription_id}/resourceGroups/{cand}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01"
                    );
                    let rg_args = ["rest", "--method", "get", "--url", &rg_perm_url, "-o", "json"];
                    if let Some(rg_json) = run_az_json(&rg_args).await {
                        let (can_prov_rg, _) = evaluate_arm_permissions_json(&rg_json);
                        if can_prov_rg {
                            writable_resource_groups.push(cand.to_string());
                        }
                    }
                }
            }
        }
    }

    let entra_directory = evaluate_entra_app_create_permission_for_identity(
        policy_res.as_ref(),
        roles_res.as_ref(),
        is_managed_identity_user_key(account_user),
    );
    let required_rps = required_resource_providers_for_matrix(
        runtime_platform,
        database_placement,
        network_access_mode,
    );
    let matrix_key = format!(
        "{runtime_platform}|{database_placement}|{network_access_mode}"
    );
    let (
        registered_providers,
        total_providers,
        missing_providers,
        rp_register_commands,
        policy_and_providers,
        runtime_discovery_registered_providers,
        runtime_discovery_total_providers,
        runtime_discovery_missing_providers,
        runtime_discovery_rp_commands,
    ) = match provider_res.as_ref().and_then(Value::as_array) {
        Some(arr) => {
            let namespaces: Vec<String> = arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            let (reg, tot, miss, cmds) =
                evaluate_registered_providers_for_list(&namespaces, &required_rps, subscription_id);
            let (rt_reg, rt_tot, rt_miss, rt_cmds) = evaluate_registered_providers_for_list(
                &namespaces,
                RUNTIME_DISCOVERY_RESOURCE_PROVIDERS,
                subscription_id,
            );
            let st = if miss.is_empty() { "verified" } else { "missing" };
            (reg, tot, miss, cmds, st, rt_reg, rt_tot, rt_miss, rt_cmds)
        }
        None => (
            0,
            required_rps.len(),
            Vec::new(),
            Vec::new(),
            "unknown",
            0,
            RUNTIME_DISCOVERY_RESOURCE_PROVIDERS.len(),
            Vec::new(),
            Vec::new(),
        ),
    };
    let policy_inspection = Some(
        crate::hub_bootstrap_policy_inspector::probe_readonly_policy_assignments(
            subscription_id,
            probed_rg_out.as_deref(),
        )
        .await,
    );

    let (split_privilege_mode, mut detail, mut detail_ko) = build_permissions_probe_summary_for_scope(
        subscription_role,
        rbac_delegation,
        entra_directory,
        &missing_providers,
        permission_scope.as_deref(),
        probed_rg_out.as_deref(),
    );
    if subscription_role == "missing" && !writable_resource_groups.is_empty() {
        let joined = writable_resource_groups.join(", ");
        detail = format!(
            "RG-scoped Contributor detected on existing resource group(s): {joined}. Select one in Step 2 to proceed without subscription-wide permissions."
        );
        detail_ko = format!(
            "RG 범위 Contributor 권한이 감지되었습니다(배포 가능 RG: {joined}). 2단계에서 해당 기존 리소스 그룹을 선택하면 구독 전체 권한 없이 배포할 수 있습니다."
        );
    }

    Some(AzurePermissionsProbe {
        checked_at: format_unix_rfc3339(now_unix_secs()),
        subscription_id: subscription_id.to_string(),
        account_user: account_user.map(str::to_string),
        permission_scope,
        probed_resource_group: probed_rg_out,
        writable_resource_groups,
        can_register_providers,
        probed_matrix_key: Some(matrix_key),
        subscription_role: subscription_role.to_string(),
        rbac_delegation: rbac_delegation.to_string(),
        entra_directory: entra_directory.to_string(),
        policy_and_providers: policy_and_providers.to_string(),
        split_privilege_mode,
        registered_providers,
        total_providers,
        missing_providers,
        rp_register_commands,
        runtime_discovery_registered_providers,
        runtime_discovery_total_providers,
        runtime_discovery_missing_providers,
        runtime_discovery_rp_commands,
        policy_inspection,
        detail,
        detail_ko,
    })
}

/// Attempts to register missing Azure Resource Providers using the active Azure CLI identity.
/// Returns `(registered_or_started, failed_namespaces, first_error_detail)`.
pub async fn register_missing_resource_providers(
    subscription_id: &str,
    namespaces: &[String],
) -> (Vec<String>, Vec<String>, Option<String>) {
    if !is_valid_uuid_like(subscription_id) {
        return (
            Vec::new(),
            namespaces.to_vec(),
            Some(String::from("Invalid Azure subscription ID")),
        );
    }
    let mut succeeded = Vec::new();
    let mut failed = Vec::new();
    let mut first_err: Option<String> = None;
    for ns in namespaces {
        let trimmed = ns.trim();
        let valid_ns = !trimmed.is_empty()
            && trimmed.len() <= 80
            && trimmed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
        if !valid_ns {
            failed.push(ns.clone());
            continue;
        }
        let mut cmd = Command::new("az");
        cmd.args([
            "provider",
            "register",
            "--namespace",
            trimmed,
            "--subscription",
            subscription_id,
            "-o",
            "none",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
        let outcome = match cmd.spawn() {
            Ok(child) => tokio::time::timeout(
                Duration::from_secs(20),
                child.wait_with_output(),
            )
            .await
            .ok()
            .and_then(Result::ok),
            Err(_) => None,
        };
        match outcome {
            Some(out) if out.status.success() => succeeded.push(trimmed.to_string()),
            Some(out) => {
                failed.push(trimmed.to_string());
                if first_err.is_none() {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if !stderr.is_empty() {
                        first_err = Some(stderr.chars().take(320).collect());
                    }
                }
            }
            None => {
                failed.push(trimmed.to_string());
                if first_err.is_none() {
                    first_err = Some(String::from("az provider register timed out or failed to launch"));
                }
            }
        }
    }
    (succeeded, failed, first_err)
}

/// Classifies resource-group creation permission handoffs (`azure_rg_admin`).
#[must_use]
pub fn classify_rg_creation_handoff(
    handoff_tag: &str,
    _lower_log: &str,
    error_detail: Option<String>,
    handoff_cmds: Option<String>,
) -> Option<crate::hub_bootstrap_exec::FailureClassification> {
    if handoff_tag == "azure_rg_admin" {
        return Some(crate::hub_bootstrap_exec::FailureClassification {
            category: String::from("azure_rg_creation_denied"),
            retryable: false,
            is_handoff: true,
            remediation: String::from("Deployment paused because the target Resource Group does not exist yet and the signed-in account lacks subscription-level Resource Group creation permission. Have an Azure Subscription Contributor/Owner run the commands below once (or select an existing RG where you hold Contributor in Step 2), click Verify Handoff, then click Resume."),
            remediation_ko: String::from("대상 리소스 그룹이 아직 없으며 로그인된 계정에 구독 수준 리소스 그룹 생성 권한이 없어 배포가 일시 중지되었습니다. Azure 구독 Contributor/Owner 계정으로 아래 명령을 1회 실행(또는 2단계에서 권한이 있는 기존 RG를 선택)한 뒤 '권한 반영 확인' → '작업 재개'를 누르세요."),
            error_detail,
            handoff_role: Some(String::from("Azure Subscription Contributor or Owner (subscription scope)")),
            handoff_role_ko: Some(String::from("Azure 구독 Contributor 또는 Owner (구독 범위)")),
            handoff_wrong_role_note: Some(String::from("RG-scoped Contributors can deploy inside an existing Resource Group, but cannot create a new Resource Group at subscription scope.")),
            handoff_wrong_role_note_ko: Some(String::from("RG 범위 Contributor 계정은 이미 존재하는 리소스 그룹 내부 배포만 가능하며, 구독 범위에 새 리소스 그룹을 생성할 수 없습니다.")),
            handoff_commands: handoff_cmds,
            missing_tags: Vec::new(),
        });
    }
    None
}

/// Parses target RG name from an `azure_rg_admin` handoff block.
#[must_use]
pub fn parse_rg_handoff_target(handoff_commands: &str) -> Option<String> {
    for raw_line in handoff_commands.lines() {
        let line = raw_line.trim();
        if line.starts_with("az group create") {
            if let Some(name) = extract_quoted_flag(line, "--name")
                .or_else(|| extract_quoted_flag(line, "-n"))
            {
                if is_safe_rg_for_arm_url(&name) {
                    return Some(name);
                }
            }
        }
    }
    None
}

fn extract_quoted_flag(line: &str, flag: &str) -> Option<String> {
    let idx = line.find(flag)?;
    let rest = line[idx + flag.len()..].trim_start();
    if let Some(after_q) = rest.strip_prefix('"') {
        let end = after_q.find('"')?;
        Some(after_q[..end].to_string())
    } else if let Some(after_q) = rest.strip_prefix('\'') {
        let end = after_q.find('\'')?;
        Some(after_q[..end].to_string())
    } else {
        let token = rest.split_whitespace().next()?;
        Some(token.to_string())
    }
}

/// Parses `az role assignment create` commands from an `azure_rbac_admin` handoff block.
#[must_use]
pub fn parse_rbac_handoff_commands(handoff_commands: &str) -> Vec<ParsedRbacAssignment> {
    let mut required = true;
    let mut items = Vec::new();
    for raw_line in handoff_commands.lines() {
        let line = raw_line.trim();
        if line.starts_with('#') {
            if line.to_ascii_lowercase().contains("optional") {
                required = false;
            }
            continue;
        }
        if !line.starts_with("az role assignment create") {
            continue;
        }
        let Some(assignee) = extract_quoted_flag(line, "--assignee-object-id") else {
            continue;
        };
        let Some(role) = extract_quoted_flag(line, "--role") else {
            continue;
        };
        let Some(scope) = extract_quoted_flag(line, "--scope") else {
            continue;
        };
        items.push(ParsedRbacAssignment {
            assignee_object_id: assignee,
            role,
            scope,
            required,
        });
    }
    items
}

/// Checks whether a parsed RBAC assignment matches any item in an `az role assignment list -o json` response.
#[must_use]
pub fn matches_azure_role_assignment(
    expected: &ParsedRbacAssignment,
    assignments_json: &[Value],
) -> bool {
    let exp_role_low = expected.role.to_ascii_lowercase();
    let exp_scope_low = expected.scope.trim_end_matches('/').to_ascii_lowercase();
    assignments_json.iter().any(|a| {
        let role_name = a
            .get("roleDefinitionName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let role_def_id = a
            .get("roleDefinitionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let role_match = role_name == exp_role_low || role_def_id.ends_with(&format!("/{exp_role_low}"));
        if !role_match {
            return false;
        }
        let actual_scope = a
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        // Inherited parent scope (e.g. subscription or resource group) also satisfies a child scope.
        actual_scope == exp_scope_low || exp_scope_low.starts_with(&format!("{actual_scope}/"))
    })
}

fn short_scope_label(scope: &str) -> String {
    let trimmed = scope.trim_end_matches('/');
    if let Some(last) = trimmed.rsplit('/').next() {
        if trimmed.contains("/providers/") {
            return last.to_string();
        }
        if trimmed.starts_with("/subscriptions/") && trimmed.matches('/').count() == 2 {
            return String::from("subscription");
        }
    }
    trimmed.to_string()
}

fn short_id(id: &str) -> &str {
    if id.len() > 8 {
        &id[..8]
    } else {
        id
    }
}

/// Parses target identifiers from an `entra_app_admin` handoff block.
#[must_use]
pub fn parse_entra_handoff_target(handoff_commands: &str) -> ParsedEntraTarget {
    let mut target = ParsedEntraTarget {
        display_name: None,
        app_id: None,
        owner_object_id: None,
        sp_id: None,
        app_role_principal_id: None,
        app_role_id: None,
    };
    for raw_line in handoff_commands.lines() {
        let line = raw_line.trim();
        if line.starts_with('#') {
            continue;
        }
        if target.display_name.is_none() && line.contains("--display-name") {
            target.display_name = extract_quoted_flag(line, "--display-name");
        }
        if target.app_id.is_none() && line.contains("--id") {
            if let Some(id_val) = extract_quoted_flag(line, "--id") {
                if !id_val.starts_with('$') && is_valid_uuid_like(&id_val) {
                    target.app_id = Some(id_val);
                }
            }
        }
        if target.owner_object_id.is_none() && line.contains("--owner-object-id") {
            if let Some(oid) = extract_quoted_flag(line, "--owner-object-id") {
                if is_valid_uuid_like(&oid) {
                    target.owner_object_id = Some(oid);
                }
            }
        }
        if line.contains("/servicePrincipals/") && line.contains("/appRoleAssignedTo") {
            if let Some(idx) = line.find("/servicePrincipals/") {
                let after = &line[idx + "/servicePrincipals/".len()..];
                if let Some(end) = after.find('/') {
                    let sp = &after[..end];
                    if is_valid_uuid_like(sp) {
                        target.sp_id = Some(sp.to_string());
                    }
                }
            }
            if let Some(body) = extract_quoted_flag(line, "--body") {
                if let Ok(parsed) = serde_json::from_str::<Value>(&body) {
                    if let Some(pid) = parsed.get("principalId").and_then(Value::as_str) {
                        if is_valid_uuid_like(pid) {
                            target.app_role_principal_id = Some(pid.to_string());
                        }
                    }
                    if let Some(rid) = parsed.get("appRoleId").and_then(Value::as_str) {
                        if is_valid_uuid_like(rid) {
                            target.app_role_id = Some(rid.to_string());
                        }
                    }
                }
            }
        }
    }
    target
}

/// Evaluates parsed RBAC commands against a map of `assignee_object_id -> role assignments JSON`.
#[must_use]
pub fn evaluate_rbac_handoff_verification(
    parsed: &[ParsedRbacAssignment],
    assignments_by_assignee: &BTreeMap<String, Vec<Value>>,
) -> HandoffVerificationResult {
    let mut items = Vec::with_capacity(parsed.len());
    let mut required_total = 0usize;
    let mut required_verified = 0usize;
    let mut optional_total = 0usize;
    let mut optional_verified = 0usize;

    for req in parsed {
        let list = assignments_by_assignee
            .get(&req.assignee_object_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let ok = matches_azure_role_assignment(req, list);
        if req.required {
            required_total += 1;
            if ok {
                required_verified += 1;
            }
        } else {
            optional_total += 1;
            if ok {
                optional_verified += 1;
            }
        }
        let scope_short = short_scope_label(&req.scope);
        items.push(HandoffCheckItem {
            label: format!("{} ({}… @ {})", req.role, short_id(&req.assignee_object_id), scope_short),
            required: req.required,
            verified: ok,
            detail: if ok {
                format!("Assigned on {scope_short}")
            } else {
                format!("Not yet observed on {scope_short}")
            },
        });
    }

    let verified = required_total > 0 && required_verified == required_total;
    let (summary, summary_ko) = if verified {
        (
            format!(
                "All {required_verified}/{required_total} required Azure RBAC assignments verified ({optional_verified}/{optional_total} optional). You can now click Resume."
            ),
            format!(
                "필수 Azure RBAC 역할 할당 {required_verified}/{required_total}건이 모두 확인되었습니다 (선택 {optional_verified}/{optional_total}건). 이제 '작업 재개'를 누르세요."
            ),
        )
    } else {
        (
            format!(
                "{required_verified}/{required_total} required Azure RBAC assignments verified. Run the remaining commands as Azure Subscription Owner or User Access Administrator, wait 15–30 seconds for propagation, then verify again."
            ),
            format!(
                "필수 Azure RBAC 역할 할당 {required_verified}/{required_total}건만 확인되었습니다. Azure 구독 Owner 또는 User Access Administrator 계정으로 남은 명령을 실행한 뒤 15~30초 후 다시 확인하세요."
            ),
        )
    };

    HandoffVerificationResult {
        checked_at: format_unix_rfc3339(now_unix_secs()),
        category: String::from("rbac_role_assignment_denied"),
        verified,
        required_total,
        required_verified,
        optional_total,
        optional_verified,
        items,
        summary,
        summary_ko,
    }
}

/// Parses `az provider register --namespace ...` commands from an `azure_provider_admin` handoff block.
#[must_use]
pub fn parse_provider_handoff_commands(handoff_commands: &str) -> Vec<String> {
    let mut namespaces = Vec::new();
    for raw_line in handoff_commands.lines() {
        let line = raw_line.trim();
        if line.starts_with('#') || !line.starts_with("az provider register") {
            continue;
        }
        let ns = extract_quoted_flag(line, "--namespace")
            .or_else(|| extract_quoted_flag(line, "-n"));
        if let Some(ns) = ns.filter(|s| !s.is_empty()) {
            if !namespaces.iter().any(|x: &String| x.eq_ignore_ascii_case(&ns)) {
                namespaces.push(ns);
            }
        }
    }
    namespaces
}

/// Evaluates whether every required Resource Provider namespace from a handoff block is Registered.
#[must_use]
pub fn evaluate_provider_handoff_verification(
    required_namespaces: &[String],
    registered_namespaces: &[String],
) -> HandoffVerificationResult {
    let reg_set: BTreeSet<String> = registered_namespaces
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let mut items = Vec::new();
    for ns in required_namespaces {
        let ok = reg_set.contains(&ns.to_ascii_lowercase());
        items.push(HandoffCheckItem {
            label: format!("Resource Provider: {ns}"),
            required: true,
            verified: ok,
            detail: if ok {
                String::from("Registered")
            } else {
                String::from("NotRegistered — awaiting subscription admin registration")
            },
        });
    }
    let required_total = items.len();
    let required_verified = items.iter().filter(|i| i.verified).count();
    let verified = required_total > 0 && required_verified == required_total;
    let (summary, summary_ko) = if verified {
        (
            format!("All {required_verified}/{required_total} required Azure Resource Providers are Registered. You can now click Resume."),
            format!("필수 Azure 리소스 공급자 {required_verified}/{required_total}개가 모두 등록(Registered)되었습니다. 이제 '작업 재개'를 누르세요."),
        )
    } else {
        (
            format!("{required_verified}/{required_total} required Azure Resource Providers registered. Have a Subscription Contributor/Owner run the `az provider register` commands above, then verify again."),
            format!("필수 Azure 리소스 공급자 {required_verified}/{required_total}개만 등록되었습니다. 구독 Contributor/Owner 계정으로 위 `az provider register` 명령을 실행한 뒤 다시 확인하세요."),
        )
    };
    HandoffVerificationResult {
        checked_at: format_unix_rfc3339(now_unix_secs()),
        category: String::from("azure_provider_registration_denied"),
        verified,
        required_total,
        required_verified,
        optional_total: 0,
        optional_verified: 0,
        items,
        summary,
        summary_ko,
    }
}

/// Evaluates RG creation + write-permission verification for `azure_rg_creation_denied`.
#[must_use]
pub fn evaluate_rg_handoff_verification(
    rg_name: Option<&str>,
    exists: bool,
    can_write_resources: Option<bool>,
) -> HandoffVerificationResult {
    let label = format!("Resource Group: {}", rg_name.unwrap_or("target"));
    let write_verified = can_write_resources.unwrap_or(exists);
    let mut items = vec![HandoffCheckItem {
        label,
        required: true,
        verified: exists,
        detail: if exists {
            String::from("Resource Group exists and is reachable")
        } else {
            String::from("Resource Group not yet created or not visible to active identity")
        },
    }];
    if exists {
        if let Some(can_write) = can_write_resources {
            items.push(HandoffCheckItem {
                label: String::from("Resource Group Contributor Permission"),
                required: true,
                verified: can_write,
                detail: if can_write {
                    String::from("Active identity can deploy resources in this Resource Group")
                } else {
                    String::from("Resource Group exists, but active identity still lacks Contributor write permission on it")
                },
            });
        }
    }
    let verified = exists && write_verified;
    let required_total = items.len();
    let required_verified = items.iter().filter(|i| i.verified).count();
    let (summary, summary_ko) = if verified {
        (
            String::from("Target Resource Group and Contributor access verified. You can now click Resume."),
            String::from("대상 리소스 그룹 및 Contributor 권한이 확인되었습니다. 이제 '작업 재개'를 누르세요."),
        )
    } else if exists {
        (
            String::from("Target Resource Group exists, but the active identity still lacks Contributor permission on it. Run the role assignment command above, then verify again."),
            String::from("대상 리소스 그룹은 생성되었으나 현재 계정에 Contributor 권한이 아직 없습니다. 위 역할 할당 명령을 실행한 뒤 다시 확인하세요."),
        )
    } else {
        (
            String::from("Target Resource Group is not yet visible. Have a Subscription Contributor/Owner run the commands above, then verify again."),
            String::from("대상 리소스 그룹이 아직 확인되지 않았습니다. 구독 Contributor/Owner 계정으로 위 명령을 실행한 뒤 다시 확인하세요."),
        )
    };
    HandoffVerificationResult {
        checked_at: format_unix_rfc3339(now_unix_secs()),
        category: String::from("azure_rg_creation_denied"),
        verified,
        required_total,
        required_verified,
        optional_total: 0,
        optional_verified: 0,
        items,
        summary,
        summary_ko,
    }
}

/// Runs live read-only verification for the active privileged handoff block.
pub async fn verify_privileged_handoff(
    category: &str,
    handoff_commands: &str,
    subscription_id: Option<&str>,
) -> HandoffVerificationResult {
    verify_privileged_handoff_with_context(category, handoff_commands, subscription_id, None, false)
        .await
}

/// Context-aware live read-only verification supporting RG Contributor readback and zero-Graph Managed Identities.
pub async fn verify_privileged_handoff_with_context(
    category: &str,
    handoff_commands: &str,
    subscription_id: Option<&str>,
    configured_entra_app_id: Option<&str>,
    is_managed_identity: bool,
) -> HandoffVerificationResult {
    if category == "azure_rg_creation_denied" {
        let rg_name = parse_rg_handoff_target(handoff_commands);
        let valid_sub = subscription_id.filter(|s| is_valid_uuid_like(s));
        let exists = if let Some(ref rg) = rg_name {
            if let Some(sub) = valid_sub {
                run_az_json(&["group", "show", "-n", rg, "--subscription", sub, "-o", "json"])
                    .await
                    .is_some()
            } else {
                run_az_json(&["group", "show", "-n", rg, "-o", "json"])
                    .await
                    .is_some()
            }
        } else {
            false
        };
        let can_write_resources = if exists {
            if let (Some(rg), Some(sub)) = (rg_name.as_deref(), valid_sub) {
                let perms_url = format!(
                    "https://management.azure.com/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01"
                );
                run_az_json(&["rest", "--method", "get", "--url", &perms_url, "-o", "json"])
                    .await
                    .map(|json| evaluate_arm_permissions_detailed(&json).0)
            } else {
                None
            }
        } else {
            None
        };
        return evaluate_rg_handoff_verification(rg_name.as_deref(), exists, can_write_resources);
    }
    if category == "azure_provider_registration_denied" {
        let required_ns = parse_provider_handoff_commands(handoff_commands);
        let reg_res = if let Some(sub) = subscription_id.filter(|s| is_valid_uuid_like(s)) {
            run_az_json(&[
                "provider",
                "list",
                "--subscription",
                sub,
                "--query",
                "[?registrationState=='Registered'].namespace",
                "-o",
                "json",
            ])
            .await
        } else {
            run_az_json(&[
                "provider",
                "list",
                "--query",
                "[?registrationState=='Registered'].namespace",
                "-o",
                "json",
            ])
            .await
        };
        let registered: Vec<String> = reg_res
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        return evaluate_provider_handoff_verification(&required_ns, &registered);
    }
    if category == "rbac_role_assignment_denied" {
        let parsed = parse_rbac_handoff_commands(handoff_commands);
        // Collect any RG scopes referenced in the handoff (e.g. AcrPull on an ACR inside the RG)
        // so RG-scoped Contributor identities (User or UAMI) lacking subscription-level
        // roleAssignments/read can still verify inherited subscription-level assignments via
        // `--scope /subscriptions/{sub}/resourceGroups/{rg} --include-inherited`.
        let rg_fallback_scopes: BTreeSet<String> = parsed
            .iter()
            .filter_map(|p| {
                let lower = p.scope.to_ascii_lowercase();
                let rg_idx = lower.find("/resourcegroups/")?;
                let after = &p.scope[rg_idx + "/resourcegroups/".len()..];
                let rg_name = after.split('/').next().filter(|s| !s.is_empty())?;
                Some(format!("{}/resourceGroups/{rg_name}", &p.scope[..rg_idx]))
            })
            .collect();
        let mut by_assignee: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        let unique_assignees: BTreeSet<String> = parsed
            .iter()
            .map(|p| p.assignee_object_id.clone())
            .collect();
        for assignee in unique_assignees {
            let res = if let Some(sub) = subscription_id.filter(|s| is_valid_uuid_like(s)) {
                run_az_json(&[
                    "role",
                    "assignment",
                    "list",
                    "--assignee",
                    &assignee,
                    "--all",
                    "--subscription",
                    sub,
                    "-o",
                    "json",
                ])
                .await
            } else {
                run_az_json(&[
                    "role",
                    "assignment",
                    "list",
                    "--assignee",
                    &assignee,
                    "--all",
                    "-o",
                    "json",
                ])
                .await
            };
            let mut list = res
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
            if list.is_empty() {
                for rg_scope in &rg_fallback_scopes {
                    let rg_res = if let Some(sub) = subscription_id.filter(|s| is_valid_uuid_like(s)) {
                        run_az_json(&[
                            "role",
                            "assignment",
                            "list",
                            "--assignee",
                            &assignee,
                            "--scope",
                            rg_scope,
                            "--include-inherited",
                            "--subscription",
                            sub,
                            "-o",
                            "json",
                        ])
                        .await
                    } else {
                        run_az_json(&[
                            "role",
                            "assignment",
                            "list",
                            "--assignee",
                            &assignee,
                            "--scope",
                            rg_scope,
                            "--include-inherited",
                            "-o",
                            "json",
                        ])
                        .await
                    };
                    if let Some(arr) = rg_res.and_then(|v| v.as_array().cloned()) {
                        list.extend(arr);
                    }
                }
            }
            by_assignee.insert(assignee, list);
        }
        return evaluate_rbac_handoff_verification(&parsed, &by_assignee);
    }

    // Entra ID handoff verification
    let target = parse_entra_handoff_target(handoff_commands);
    let mut items = Vec::new();
    let mut resolved_app_id = target.app_id.clone().or_else(|| {
        configured_entra_app_id
            .map(str::trim)
            .filter(|s| is_valid_uuid_like(s))
            .map(str::to_string)
    });

    if resolved_app_id.is_none() {
        if let Some(ref name) = target.display_name {
            if let Some(apps) = run_az_json(&["ad", "app", "list", "--display-name", name, "-o", "json"]).await {
                if let Some(id) = apps
                    .as_array()
                    .and_then(|arr| arr.first())
                    .and_then(|a| a.get("appId"))
                    .and_then(Value::as_str)
                {
                    resolved_app_id = Some(id.to_string());
                }
            }
        }
    }

    let app_exists = if let Some(ref app_id) = resolved_app_id {
        run_az_json(&["ad", "app", "show", "--id", app_id, "-o", "json"])
            .await
            .is_some()
    } else {
        false
    };
    if !app_exists && is_managed_identity {
        let has_configured_app = resolved_app_id.is_some();
        let detail = if let Some(ref app_id) = resolved_app_id {
            format!(
                "Managed Identity lacks Microsoft Graph read scope to verify appId={app_id} remotely; pre-configured ENTRA_APP_ID is set — click Resume after Entra Admin finishes."
            )
        } else {
            String::from("Managed Identity cannot query Microsoft Graph. After Entra Admin creates the app, paste the resulting ENTRA_APP_ID into Step 2 (Pre-existing Entra App ID) and click Resume.")
        };
        let (summary, summary_ko) = if has_configured_app {
            (
                String::from("Pre-existing Entra App ID is configured under Managed Identity (Microsoft Graph read unavailable). You can click Resume once Entra Admin finishes."),
                String::from("Managed Identity는 Microsoft Graph 조회 권한이 없으나 사전 생성된 Entra App ID가 설정되어 있습니다. Entra 관리자 작업 완료 후 '작업 재개'를 누르세요."),
            )
        } else {
            (
                String::from("Managed Identity cannot query Microsoft Graph to auto-discover the Entra App. Enter the Entra Admin's ENTRA_APP_ID in Step 2, then verify or click Resume."),
                String::from("Managed Identity는 Microsoft Graph 조회 권한이 없어 Entra 앱을 자동 탐색할 수 없습니다. 2단계에 Entra 관리자가 발급한 ENTRA_APP_ID를 입력한 뒤 다시 확인하거나 '작업 재개'를 누르세요."),
            )
        };
        return HandoffVerificationResult {
            checked_at: format_unix_rfc3339(now_unix_secs()),
            category: category.to_string(),
            verified: has_configured_app,
            required_total: 1,
            required_verified: usize::from(has_configured_app),
            optional_total: 0,
            optional_verified: 0,
            items: vec![HandoffCheckItem {
                label: format!(
                    "Entra App Registration ({})",
                    target
                        .display_name
                        .as_deref()
                        .or(resolved_app_id.as_deref())
                        .unwrap_or("app")
                ),
                required: true,
                verified: has_configured_app,
                detail,
            }],
            summary,
            summary_ko,
        };
    }
    items.push(HandoffCheckItem {
        label: format!(
            "Entra App Registration ({})",
            target
                .display_name
                .as_deref()
                .or(resolved_app_id.as_deref())
                .unwrap_or("app")
        ),
        required: true,
        verified: app_exists,
        detail: if app_exists {
            format!("Verified appId={}", resolved_app_id.as_deref().unwrap_or("ok"))
        } else {
            String::from("App registration not yet found in Microsoft Entra ID")
        },
    });

    if let Some(ref app_id) = resolved_app_id {
        let sp_json = run_az_json(&["ad", "sp", "show", "--id", app_id, "-o", "json"]).await;
        let sp_id = sp_json
            .as_ref()
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| target.sp_id.clone());
        let sp_ok = sp_id.is_some();
        items.push(HandoffCheckItem {
            label: String::from("Entra Service Principal"),
            required: true,
            verified: sp_ok,
            detail: if sp_ok {
                String::from("Service Principal verified")
            } else {
                String::from("Service Principal not yet created")
            },
        });

        if let Some(ref owner_oid) = target.owner_object_id {
            let owners = run_az_json(&["ad", "app", "owner", "list", "--id", app_id, "-o", "json"]).await;
            let owner_ok = owners
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
                .iter()
                .any(|o| {
                    o.get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id.eq_ignore_ascii_case(owner_oid))
                });
            items.push(HandoffCheckItem {
                label: format!("Deployer App Owner ({}…)", short_id(owner_oid)),
                required: true,
                verified: owner_ok,
                detail: if owner_ok {
                    String::from("Deployer is registered as app owner")
                } else {
                    String::from("Deployer not yet listed as app owner")
                },
            });
        }

        if let (Some(ref sid), Some(ref pid), Some(ref rid)) =
            (&sp_id, &target.app_role_principal_id, &target.app_role_id)
        {
            let uri = format!("https://graph.microsoft.com/v1.0/servicePrincipals/{sid}/appRoleAssignedTo");
            let assigned = run_az_json(&["rest", "--method", "get", "--uri", &uri, "-o", "json"]).await;
            let role_ok = assigned
                .and_then(|v| v.get("value").and_then(Value::as_array).cloned())
                .unwrap_or_default()
                .iter()
                .any(|row| {
                    row.get("principalId")
                        .and_then(Value::as_str)
                        .is_some_and(|p| p.eq_ignore_ascii_case(pid))
                        && row
                            .get("appRoleId")
                            .and_then(Value::as_str)
                            .is_some_and(|r| r.eq_ignore_ascii_case(rid))
                });
            items.push(HandoffCheckItem {
                label: String::from("Entra Owner App Role Assignment"),
                required: true,
                verified: role_ok,
                detail: if role_ok {
                    String::from("Owner appRole assignment verified")
                } else {
                    String::from("Owner appRole assignment not yet observed")
                },
            });
        }
    }

    let required_total = items.iter().filter(|i| i.required).count();
    let required_verified = items.iter().filter(|i| i.required && i.verified).count();
    let verified = required_total > 0 && required_verified == required_total;
    let (summary, summary_ko) = if verified {
        (
            format!("All {required_verified}/{required_total} required Entra ID handoff checks verified. You can now click Resume."),
            format!("필수 Entra ID 핸드오프 항목 {required_verified}/{required_total}건이 모두 확인되었습니다. 이제 '작업 재개'를 누르세요."),
        )
    } else {
        (
            format!("{required_verified}/{required_total} required Entra ID handoff checks verified. Run the commands as an Entra Application Administrator, then verify again."),
            format!("필수 Entra ID 핸드오프 항목 {required_verified}/{required_total}건만 확인되었습니다. Entra 앱 관리자 계정으로 명령을 실행한 뒤 다시 확인하세요."),
        )
    };

    HandoffVerificationResult {
        checked_at: format_unix_rfc3339(now_unix_secs()),
        category: category.to_string(),
        verified,
        required_total,
        required_verified,
        optional_total: 0,
        optional_verified: 0,
        items,
        summary,
        summary_ko,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn arm_permissions_distinguish_owner_contributor_uaa_reader() {
        let owner = json!({ "value": [{ "actions": ["*"], "notActions": [] }] });
        assert_eq!(evaluate_arm_permissions_json(&owner), (true, true));

        let contributor = json!({
            "value": [{
                "actions": ["*"],
                "notActions": [
                    "Microsoft.Authorization/*/Delete",
                    "Microsoft.Authorization/*/Write",
                    "Microsoft.Authorization/elevateAccess/Action"
                ]
            }]
        });
        assert_eq!(evaluate_arm_permissions_json(&contributor), (true, false));

        let uaa = json!({
            "value": [{
                "actions": ["*/read", "Microsoft.Authorization/*"],
                "notActions": []
            }]
        });
        assert_eq!(evaluate_arm_permissions_json(&uaa), (false, true));

        let reader = json!({ "value": [{ "actions": ["*/read"], "notActions": [] }] });
        assert_eq!(evaluate_arm_permissions_json(&reader), (false, false));
    }

    #[test]
    fn entra_app_create_permission_evaluates_roles_and_policy() {
        let restricted = json!({ "defaultUserRolePermissions": { "allowedToCreateApps": false } });
        let allowed = json!({ "defaultUserRolePermissions": { "allowedToCreateApps": true } });
        let caa_roles = json!({ "value": [{ "displayName": "Cloud Application Administrator" }] });
        let no_roles = json!({ "value": [] });

        assert_eq!(
            evaluate_entra_app_create_permission(Some(&restricted), Some(&no_roles)),
            "handoff_required"
        );
        assert_eq!(
            evaluate_entra_app_create_permission(Some(&restricted), Some(&caa_roles)),
            "verified"
        );
        assert_eq!(
            evaluate_entra_app_create_permission(Some(&allowed), Some(&no_roles)),
            "verified"
        );
        assert_eq!(evaluate_entra_app_create_permission(None, None), "unknown");
        assert!(is_managed_identity_user_key(Some("userAssignedIdentity:MSIResource-123")));
        assert!(is_managed_identity_user_key(Some("systemAssignedIdentity")));
        assert!(!is_managed_identity_user_key(Some("admin@contoso.onmicrosoft.com")));
        assert_eq!(
            evaluate_entra_app_create_permission_for_identity(None, None, true),
            "handoff_required"
        );
        assert_eq!(
            evaluate_entra_app_create_permission_for_identity(None, None, false),
            "unknown"
        );
        let (mi_split, mi_en, mi_ko) = build_permissions_probe_summary_for_scope(
            "verified",
            "verified",
            "handoff_required",
            &[],
            Some("subscription"),
            None,
        );
        assert!(mi_split);
        assert!(mi_en.contains("Entra Cloud Application Administrator"));
        assert!(mi_ko.contains("Entra Cloud Application Administrator"));
    }

    #[test]
    fn parse_and_verify_rbac_handoff_handles_required_and_optional_roles() {
        let snippet = r#"
# Run as Azure Subscription Owner or User Access Administrator (NOT Entra ID Admin):
az account set --subscription "635f8861-9d50-4b05-b1f9-1ae35cf98389"
az role assignment create --assignee-object-id "3885feb9-291d-4679-ba03-7f3d396f5eff" --assignee-principal-type ServicePrincipal --role "AcrPull" --scope "/subscriptions/sub1/resourceGroups/rg1/providers/Microsoft.ContainerRegistry/registries/acr1"
az role assignment create --assignee-object-id "665f7616-bfca-4605-9f80-768e5d890555" --assignee-principal-type ServicePrincipal --role "Reader" --scope "/subscriptions/sub1"
az role assignment create --assignee-object-id "665f7616-bfca-4605-9f80-768e5d890555" --assignee-principal-type ServicePrincipal --role "Cognitive Services OpenAI User" --scope "/subscriptions/sub1/resourceGroups/rg-common/providers/Microsoft.CognitiveServices/accounts/oai1"
# Optional read-only observability roles (FinOps, Monitor, Security, Log Analytics):
az role assignment create --assignee-object-id "665f7616-bfca-4605-9f80-768e5d890555" --assignee-principal-type ServicePrincipal --role "Cost Management Reader" --scope "/subscriptions/sub1"
"#;
        let parsed = parse_rbac_handoff_commands(snippet);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed.iter().filter(|p| p.required).count(), 3);
        assert_eq!(parsed.iter().filter(|p| !p.required).count(), 1);

        let mut map = BTreeMap::new();
        map.insert(
            String::from("3885feb9-291d-4679-ba03-7f3d396f5eff"),
            vec![json!({
                "roleDefinitionName": "AcrPull",
                "scope": "/subscriptions/sub1/resourceGroups/rg1/providers/Microsoft.ContainerRegistry/registries/acr1"
            })],
        );
        map.insert(
            String::from("665f7616-bfca-4605-9f80-768e5d890555"),
            vec![
                json!({ "roleDefinitionName": "Reader", "scope": "/subscriptions/sub1" }),
                json!({
                    "roleDefinitionName": "Cognitive Services OpenAI User",
                    "scope": "/subscriptions/sub1/resourceGroups/rg-common/providers/Microsoft.CognitiveServices/accounts/oai1"
                }),
            ],
        );
        let res = evaluate_rbac_handoff_verification(&parsed, &map);
        assert!(res.verified);
        assert_eq!(res.required_verified, 3);
        assert_eq!(res.required_total, 3);
        assert_eq!(res.optional_verified, 0);
        assert_eq!(res.optional_total, 1);
    }

    #[test]
    fn parse_entra_handoff_extracts_display_name_owner_and_approle() {
        let snippet = r#"
APP_ID=$(az ad app create --display-name "fdai-console-aca-abcd1234" --sign-in-audience AzureADMyOrg --query appId -o tsv)
az ad app owner add --id "$APP_ID" --owner-object-id "06bda9ea-890b-429d-b613-31e3de832403"
"#;
        let parsed = parse_entra_handoff_target(snippet);
        assert_eq!(parsed.display_name.as_deref(), Some("fdai-console-aca-abcd1234"));
        assert_eq!(
            parsed.owner_object_id.as_deref(),
            Some("06bda9ea-890b-429d-b613-31e3de832403")
        );
        assert!(parsed.app_id.is_none());
    }

    #[test]
    fn required_providers_for_matrix_excludes_unused_aks_and_managed_pg_providers() {
        let aca_self =
            required_resource_providers_for_matrix("container-apps", "postgres-aca", "private-backends");
        assert!(aca_self.contains(&"Microsoft.App"));
        assert!(aca_self.contains(&"Microsoft.ContainerRegistry"));
        assert!(aca_self.contains(&"Microsoft.Storage"));
        let (rt_reg, rt_tot, rt_miss, rt_cmds) = evaluate_registered_providers_for_list(
            &[String::from("Microsoft.ResourceGraph"), String::from("Microsoft.Insights")],
            RUNTIME_DISCOVERY_RESOURCE_PROVIDERS,
            "00000000-0000-0000-0000-000000000001",
        );
        assert_eq!(rt_tot, 7);
        assert_eq!(rt_reg, 2);
        assert_eq!(rt_miss.len(), 5);
        assert!(rt_miss.iter().any(|p| p == "Microsoft.PolicyInsights"));
        assert!(rt_miss.iter().any(|p| p == "Microsoft.CostManagement"));
        assert_eq!(rt_cmds.len(), 5);
        assert!(aca_self.contains(&"Microsoft.Network"));
        assert!(!aca_self.contains(&"Microsoft.ContainerService"));
        assert!(!aca_self.contains(&"Microsoft.DBforPostgreSQL"));
        assert!(!aca_self.contains(&"Microsoft.KeyVault"));
        assert!(!aca_self.contains(&"Microsoft.CognitiveServices"));

        let aks_flex =
            required_resource_providers_for_matrix("aks", "postgres-flex", "private-backends");
        assert!(aks_flex.contains(&"Microsoft.ContainerService"));
        assert!(aks_flex.contains(&"Microsoft.DBforPostgreSQL"));
        assert!(!aks_flex.contains(&"Microsoft.App"));
    }

    #[test]
    fn rg_scoped_contributor_summary_enables_split_privilege_mode() {
        let (split, en, ko) = build_permissions_probe_summary_for_scope(
            "verified",
            "handoff_required",
            "unknown",
            &[String::from("Microsoft.App")],
            Some("resource_group"),
            Some("rg-app-dev"),
        );
        assert!(split);
        assert!(en.contains("RG-scoped Contributor verified (rg-app-dev)"));
        assert!(ko.contains("RG 범위 Contributor 권한 확인됨 (rg-app-dev)"));
    }

    #[test]
    fn parse_and_verify_provider_handoff_checks_registered_namespaces() {
        let cmds = r#"
# Run as Azure Subscription Contributor or Owner (subscription scope):
az account set --subscription "11111111-1111-1111-1111-111111111111"
az provider register --namespace "Microsoft.App" --subscription "11111111-1111-1111-1111-111111111111" --wait
az provider register --namespace "Microsoft.Storage" --subscription "11111111-1111-1111-1111-111111111111" --wait
"#;
        let parsed = parse_provider_handoff_commands(cmds);
        assert_eq!(parsed, vec!["Microsoft.App", "Microsoft.Storage"]);

        let partial = evaluate_provider_handoff_verification(
            &parsed,
            &[String::from("Microsoft.App")],
        );
        assert!(!partial.verified);
        assert_eq!(partial.required_verified, 1);
        assert_eq!(partial.required_total, 2);

        let full = evaluate_provider_handoff_verification(
            &parsed,
            &[String::from("microsoft.app"), String::from("Microsoft.Storage")],
        );
        assert!(full.verified);
        assert_eq!(full.required_verified, 2);

        let log = "\
ERROR: Required Azure Resource Provider(s) are not registered (Microsoft.App Microsoft.Storage).\n\
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_provider_admin) ---\n\
az provider register --namespace \"Microsoft.App\" --subscription \"11111111-1111-1111-1111-111111111111\" --wait\n\
--- FDAI_PRIVILEGED_HANDOFF_END ---";
        let diag = crate::hub_bootstrap_exec::classify_bootstrap_failure(log);
        assert_eq!(diag.category, "azure_provider_registration_denied");
        assert!(diag.is_handoff);
        assert!(!diag.retryable);
    }

    #[test]
    fn arm_detailed_permissions_and_rg_creation_handoff_work() {
        let contrib = json!({"value": [{"actions": ["*"], "notActions": ["Microsoft.Authorization/*/write"]}]});
        assert_eq!(evaluate_arm_permissions_detailed(&contrib), (true, false, true));
        let reader = json!({"value": [{"actions": ["*/read"], "notActions": []}]});
        assert_eq!(evaluate_arm_permissions_detailed(&reader), (false, false, false));

        let rg_log = "\
ERROR: lacks Microsoft.Resources/subscriptions/resourcegroups/write to create resource group 'rg-app-dev'\n\
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rg_admin) ---\n\
az account set --subscription \"11111111-1111-1111-1111-111111111111\"\n\
az group create --name \"rg-app-dev\" --location \"koreacentral\"\n\
--- FDAI_PRIVILEGED_HANDOFF_END ---";
        let diag = crate::hub_bootstrap_exec::classify_bootstrap_failure(rg_log);
        assert_eq!(diag.category, "azure_rg_creation_denied");
        assert!(diag.is_handoff);
        assert_eq!(
            parse_rg_handoff_target(diag.handoff_commands.as_deref().unwrap_or("")).as_deref(),
            Some("rg-app-dev")
        );

        let missing_rg = evaluate_rg_handoff_verification(Some("rg-app-dev"), false, None);
        assert!(!missing_rg.verified);
        let no_write = evaluate_rg_handoff_verification(Some("rg-app-dev"), true, Some(false));
        assert!(!no_write.verified);
        assert_eq!(no_write.required_total, 2);
        assert_eq!(no_write.required_verified, 1);
        let ready_rg = evaluate_rg_handoff_verification(Some("rg-app-dev"), true, Some(true));
        assert!(ready_rg.verified);
        assert_eq!(ready_rg.required_total, 2);
        assert_eq!(ready_rg.required_verified, 2);
    }

    #[tokio::test]
    async fn zero_graph_managed_identity_entra_handoff_verifies_when_app_id_configured() {
        let snippet = "az ad app create --display-name \"fdai-app-acme-dev\"";
        let unconfigured = verify_privileged_handoff_with_context(
            "entra_app_registration_denied",
            snippet,
            None,
            None,
            true,
        )
        .await;
        assert!(!unconfigured.verified);
        assert!(unconfigured.summary.contains("ENTRA_APP_ID"));

        let configured = verify_privileged_handoff_with_context(
            "entra_app_registration_denied",
            snippet,
            None,
            Some("11111111-2222-3333-4444-555555555555"),
            true,
        )
        .await;
        assert!(configured.verified);
        assert_eq!(configured.required_verified, 1);
    }
}
