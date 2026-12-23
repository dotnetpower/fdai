//! Read-only Azure Policy Inspector (zero-mutation preflight).
//!
//! Replaces write-based throwaway resource probes for restricted / RG-scoped enterprise customers
//! by inspecting `Microsoft.Authorization/policyAssignments` (and parameters/display names) in
//! strictly read-only mode to surface Private Endpoint mandates, Public Network Access denials,
//! Shared Key restrictions, Allowed Locations, and Deny/Tag policies before deployment or discovery.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const POLICY_PROBE_TIMEOUT_SECS: u64 = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyConstraintHit {
    pub category: String,
    pub assignment_name: String,
    pub display_name: String,
    pub enforcement_mode: String,
    pub scope_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadOnlyPolicyInspection {
    /// `"measured"` | `"not_measured"`
    pub status: String,
    pub total_assignments_scanned: usize,
    pub public_network_access_restricted: bool,
    pub shared_key_or_dataplane_restricted: bool,
    #[serde(default)]
    pub https_only_storage_mandated: bool,
    #[serde(default)]
    pub storage_default_deny_mandated: bool,
    #[serde(default)]
    pub local_auth_disabled_mandated: bool,
    #[serde(default)]
    pub subnet_nsg_mandated: bool,
    #[serde(default)]
    pub https_ingress_only_mandated: bool,
    #[serde(default)]
    pub aks_local_accounts_disabled: bool,
    pub allowed_locations_restricted: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_locations: Vec<String>,
    pub private_endpoint_mandated: bool,
    pub tag_or_naming_restricted: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<PolicyConstraintHit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recommendations: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recommendations_ko: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl ReadOnlyPolicyInspection {
    #[must_use]
    pub fn not_measured(reason: &str) -> Self {
        Self {
            status: String::from("not_measured"),
            total_assignments_scanned: 0,
            public_network_access_restricted: false,
            shared_key_or_dataplane_restricted: false,
            https_only_storage_mandated: false,
            storage_default_deny_mandated: false,
            local_auth_disabled_mandated: false,
            subnet_nsg_mandated: false,
            https_ingress_only_mandated: false,
            aks_local_accounts_disabled: false,
            allowed_locations_restricted: false,
            allowed_locations: Vec::new(),
            private_endpoint_mandated: false,
            tag_or_naming_restricted: false,
            required_tags: Vec::new(),
            constraints: Vec::new(),
            recommendations: Vec::new(),
            recommendations_ko: Vec::new(),
            error: Some(reason.to_string()),
        }
    }

    #[must_use]
    pub fn has_any_constraint(&self) -> bool {
        self.public_network_access_restricted
            || self.private_endpoint_mandated
            || self.shared_key_or_dataplane_restricted
            || self.https_only_storage_mandated
            || self.storage_default_deny_mandated
            || self.local_auth_disabled_mandated
            || self.subnet_nsg_mandated
            || self.https_ingress_only_mandated
            || self.aks_local_accounts_disabled
            || self.allowed_locations_restricted
            || self.tag_or_naming_restricted
    }
}

fn scope_kind_from_id(scope: &str) -> &'static str {
    let low = scope.to_ascii_lowercase();
    if low.contains("/resourcegroups/") {
        "resource_group"
    } else if low.contains("/managementgroups/") {
        "management_group"
    } else if low.starts_with("/subscriptions/") {
        "subscription"
    } else {
        "other"
    }
}

/// Deterministic, zero-network classifier over `az policy assignment list -o json` output.
#[must_use]
pub fn inspect_policy_assignments_from_json(raw: &Value) -> ReadOnlyPolicyInspection {
    let Some(items) = raw.as_array() else {
        return ReadOnlyPolicyInspection::not_measured("policy_assignment_list_invalid");
    };

    let mut public_net_restricted = false;
    let mut shared_key_restricted = false;
    let mut https_only_storage_mandated = false;
    let mut storage_default_deny_mandated = false;
    let mut local_auth_disabled_mandated = false;
    let mut subnet_nsg_mandated = false;
    let mut https_ingress_only_mandated = false;
    let mut aks_local_accounts_disabled = false;
    let mut allowed_locations_restricted = false;
    let mut allowed_locations_set: BTreeSet<String> = BTreeSet::new();
    let mut private_endpoint_mandated = false;
    let mut tag_or_naming_restricted = false;
    let mut required_tags_set: BTreeSet<String> = BTreeSet::new();
    let mut constraints: Vec<PolicyConstraintHit> = Vec::new();

    for item in items.iter().take(512) {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let display = item
            .get("displayName")
            .or_else(|| item.pointer("/properties/displayName"))
            .and_then(Value::as_str)
            .unwrap_or(name)
            .trim();
        let desc = item
            .get("description")
            .or_else(|| item.pointer("/properties/description"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let enforcement = item
            .get("enforcementMode")
            .or_else(|| item.pointer("/properties/enforcementMode"))
            .and_then(Value::as_str)
            .unwrap_or("Default")
            .trim();
        if enforcement.eq_ignore_ascii_case("DoNotEnforce") {
            continue;
        }
        let scope = item
            .get("scope")
            .or_else(|| item.pointer("/properties/scope"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let scope_kind = scope_kind_from_id(scope);
        let params = item
            .get("parameters")
            .or_else(|| item.pointer("/properties/parameters"));
        let def_id = item
            .get("policyDefinitionId")
            .or_else(|| item.pointer("/properties/policyDefinitionId"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let effect_val: Option<String> = params
            .and_then(|p| p.get("effect").or_else(|| p.get("Effect")))
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if effect_val
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case("disabled"))
        {
            continue;
        }

        // Extract allowed locations if present in parameters
        if let Some(locs) = params
            .and_then(|p| {
                p.get("listOfAllowedLocations")
                    .or_else(|| p.get("allowedLocations"))
            })
            .and_then(|v| v.get("value"))
            .and_then(Value::as_array)
        {
            let mut found_loc = false;
            for loc in locs {
                if let Some(s) = loc.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    allowed_locations_set.insert(s.to_ascii_lowercase());
                    found_loc = true;
                }
            }
            if found_loc {
                allowed_locations_restricted = true;
                constraints.push(PolicyConstraintHit {
                    category: String::from("allowed_locations"),
                    assignment_name: name.chars().take(80).collect(),
                    display_name: display.chars().take(120).collect(),
                    enforcement_mode: enforcement.to_string(),
                    scope_kind: scope_kind.to_string(),
                    effect: effect_val.clone(),
                });
            }
        }

        // Extract required tag key names from Azure Policy parameters (built-in & custom)
        let mut found_param_tag = false;
        if let Some(pmap) = params.and_then(Value::as_object) {
            for (pkey, pval) in pmap {
                let pkey_low = pkey.to_ascii_lowercase();
                if pkey_low == "tagname"
                    || pkey_low.starts_with("tagname")
                    || pkey_low == "tagnames"
                    || pkey_low == "requiredtag"
                    || pkey_low == "requiredtags"
                    || pkey_low == "listofrequiredtags"
                {
                    if let Some(raw_val) = pval.get("value") {
                        if let Some(s) = raw_val.as_str() {
                            for part in s.split([',', ';']) {
                                let t = part.trim();
                                if !t.is_empty() && t.len() <= 64 {
                                    required_tags_set.insert(t.to_string());
                                    found_param_tag = true;
                                }
                            }
                        } else if let Some(arr) = raw_val.as_array() {
                            for elem in arr {
                                if let Some(t) = elem.as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 64) {
                                    required_tags_set.insert(t.to_string());
                                    found_param_tag = true;
                                }
                            }
                        }
                    }
                }
            }
        }

        let hay = format!("{} {} {} {}", name, display, desc, def_id).to_ascii_lowercase();
        let hay_raw = format!("{} {} {}", name, display, desc);
        let mut matched_cats: Vec<&'static str> = Vec::new();

        // Well-known Azure Built-in Policy Definition GUIDs + keyword heuristics
        let is_builtin_pna = def_id.contains("b2982f36-99f2-4db5-8eff-283140c09693")
            || def_id.contains("0b60c0b2-2dc2-4e1c-b5c9-abbed971de53")
            || def_id.contains("55a5f08f-7956-483d-9830-2374a8522367")
            || def_id.contains("037eea7a-bd0a-46c5-9a66-03aea78705d3");
        let is_builtin_https_storage = def_id.contains("404c3081-a854-4457-ae30-26a93ef643f9");
        let is_builtin_shared_key = def_id.contains("8c6a50c6-9ffd-4ae7-986f-5fa6111f9a54");
        let is_builtin_storage_default_deny = def_id.contains("2a1a9cdf-e04d-429a-8416-3bfb72a1b26f")
            || def_id.contains("34c877ad-507e-4c82-993e-3452a6e0ad3c");
        let is_builtin_subnet_nsg = def_id.contains("e71308d3-144b-4262-b144-efdc3cc90517");
        let is_builtin_aks_local = def_id.contains("1a5b4dca-0b6f-4cf5-907c-56316bc1bf3d");
        let is_builtin_local_auth = def_id.contains("71ef260a-8f18-47b7-abcb-62d0673d94dc")
            || def_id.contains("b0f33259-77d7-4c9e-aac6-3aabcfae693c")
            || def_id.contains("1f725891-01c0-420a-9059-4fa46cb770b7");

        if is_builtin_pna
            || hay.contains("public network access")
            || hay.contains("publicnetworkaccess")
            || hay.contains("disable public")
            || hay.contains("disallow public")
            || hay.contains("no public ip")
        {
            public_net_restricted = true;
            matched_cats.push("public_network_access_disabled");
        }
        if hay.contains("private endpoint") || hay.contains("private link") || hay.contains("privatelink") {
            private_endpoint_mandated = true;
            matched_cats.push("private_endpoint_mandated");
        }
        if is_builtin_shared_key
            || hay.contains("shared key")
            || hay.contains("allowsharedkeyaccess")
            || hay.contains("key vault") && hay.contains("firewall")
        {
            shared_key_restricted = true;
            matched_cats.push("dataplane_auth_or_shared_key_restricted");
        }
        if is_builtin_https_storage
            || hay.contains("secure transfer")
            || hay.contains("supportshttpstrafficonly")
            || hay.contains("https traffic only")
        {
            https_only_storage_mandated = true;
            matched_cats.push("storage_https_only_mandated");
        }
        if is_builtin_storage_default_deny
            || (hay.contains("storage") && (hay.contains("defaultaction") || hay.contains("network access") || hay.contains("restrict network")))
            || hay.contains("allowblobpublicaccess")
        {
            storage_default_deny_mandated = true;
            matched_cats.push("storage_network_default_deny");
        }
        if is_builtin_local_auth
            || hay.contains("local authentication")
            || hay.contains("disablelocalauth")
            || hay.contains("password_auth")
            || (hay.contains("admin") && hay.contains("registry") && hay.contains("disable"))
        {
            local_auth_disabled_mandated = true;
            shared_key_restricted = true;
            matched_cats.push("local_auth_disabled");
        }
        if is_builtin_aks_local
            || hay.contains("disablelocalaccounts")
            || ((hay.contains("aks") || hay.contains("kubernetes")) && hay.contains("local account"))
        {
            aks_local_accounts_disabled = true;
            local_auth_disabled_mandated = true;
            shared_key_restricted = true;
            matched_cats.push("aks_local_accounts_disabled");
        }
        if is_builtin_subnet_nsg
            || (hay.contains("subnet") && (hay.contains("network security group") || hay.contains("nsg")))
        {
            subnet_nsg_mandated = true;
            matched_cats.push("subnet_nsg_mandated");
        }
        if hay.contains("allowinsecure")
            || (hay.contains("container app") && hay.contains("https"))
            || hay.contains("minimumtlsversion")
        {
            https_ingress_only_mandated = true;
            matched_cats.push("https_or_tls_mandated");
        }
        let has_tag_word = hay
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| w == "tag" || w == "tags");
        let mentions_tag_requirement = hay_raw.contains("태그")
            || (has_tag_word
                && (hay_raw.contains("필수")
                    || hay_raw.contains("입력")
                    || hay.contains("require")
                    || hay.contains("enforce")
                    || hay.contains("mandatory")));
        if found_param_tag
            || hay.contains("require a tag")
            || hay.contains("required tag")
            || hay.contains("mandatory tag")
            || hay.contains("tag on resource")
            || mentions_tag_requirement
            || hay.contains("naming convention")
            || hay.contains("naming policy")
        {
            tag_or_naming_restricted = true;
            matched_cats.push("tag_or_naming_policy");
            for k in crate::hub_bootstrap_tags::extract_tag_keys_from_text(&hay_raw) {
                required_tags_set.insert(k);
            }
        }

        if let Some(&primary_cat) = matched_cats.first() {
            if constraints.len() < 32 {
                constraints.push(PolicyConstraintHit {
                    category: primary_cat.to_string(),
                    assignment_name: name.chars().take(80).collect(),
                    display_name: display.chars().take(120).collect(),
                    enforcement_mode: enforcement.to_string(),
                    scope_kind: scope_kind.to_string(),
                    effect: effect_val,
                });
            }
        }
    }

    let mut recommendations = Vec::new();
    let mut recommendations_ko = Vec::new();
    if public_net_restricted || private_endpoint_mandated {
        recommendations.push(String::from(
            "Use --network-mode private-backends or full-private with Private Endpoints and AMPLS (FDAI_ALLOW_PRIVATE_LOG_WORKSPACES=1).",
        ));
        recommendations_ko.push(String::from(
            "Public Network Access 차단/Private Endpoint 정책이 감지되었습니다. --network-mode private-backends 또는 full-private 및 AMPLS 모드를 권장합니다.",
        ));
    }
    if https_only_storage_mandated {
        recommendations.push(String::from(
            "Storage Secure Transfer (HTTPS-only) policy detected; use --storage-type AzureFile (SMB over TLS + UAMI SMB OAuth) instead of NFSv4.1 (--https-only false).",
        ));
        recommendations_ko.push(String::from(
            "Storage 보안 전송(HTTPS 필수) 정책이 감지되었습니다. NFSv4.1 대신 --storage-type AzureFile(SMB over TLS + UAMI OAuth) 모드를 사용합니다(스크립트가 자동 전환도 지원).",
        ));
    }
    if storage_default_deny_mandated {
        recommendations.push(String::from(
            "Storage network restriction (defaultAction=Deny) detected; private modes create storage accounts locked from creation time.",
        ));
        recommendations_ko.push(String::from(
            "Storage 네트워크 차단(defaultAction=Deny) 정책이 감지되었습니다. Private 모드에서는 생성 시점부터 publicNetworkAccess=Disabled 및 defaultAction=Deny로 프로비저닝됩니다.",
        ));
    }
    if shared_key_restricted || local_auth_disabled_mandated {
        recommendations.push(String::from(
            "Shared Key / local auth restriction detected; deployment uses UAMI keyless auth for ACR, Storage (SMB OAuth / ARM share-rm), OpenAI, and handles Log Analytics disableLocalAuth gracefully.",
        ));
        recommendations_ko.push(String::from(
            "Shared Key 또는 로컬 인증 차단 정책이 감지되었습니다. ACR·Storage(SMB OAuth/ARM)·OpenAI는 관리 ID(UAMI) 키리스 인증을 사용하며 LAW disableLocalAuth도 자동 대응됩니다.",
        ));
    }
    if aks_local_accounts_disabled {
        recommendations.push(String::from(
            "AKS local accounts restriction detected; enable --aks-disable-local-accounts (Entra ID + Azure RBAC) when deploying on AKS.",
        ));
        recommendations_ko.push(String::from(
            "AKS 로컬 계정 비활성화 정책이 감지되었습니다. AKS 배포 시 --aks-disable-local-accounts(Entra ID + Azure RBAC) 옵션을 활성화하세요.",
        ));
    }
    if subnet_nsg_mandated {
        recommendations.push(String::from(
            "Subnet NSG requirement detected; deployment automatically attaches a minimal tagged NSG (or pass --subnet-nsg-id for a corporate NSG).",
        ));
        recommendations_ko.push(String::from(
            "서브넷 NSG 필수 정책이 감지되었습니다. 배포 시 태그가 포함된 최소 허용 NSG를 자동 연결합니다(사내 NSG 사용 시 --subnet-nsg-id 지정).",
        ));
    }
    if https_ingress_only_mandated {
        recommendations.push(String::from(
            "HTTPS/TLS-only policy detected; Container Apps enforce allowInsecure=false and PostgreSQL pins TLS 1.2.",
        ));
        recommendations_ko.push(String::from(
            "HTTPS/TLS 강제 정책이 감지되었습니다. Container Apps allowInsecure=false 및 PostgreSQL TLS 1.2가 적용됩니다.",
        ));
    }
    if allowed_locations_restricted {
        let locs: Vec<String> = allowed_locations_set.iter().cloned().collect();
        recommendations.push(format!(
            "Allowed Locations policy active; select a deployment region from: {}",
            locs.join(", ")
        ));
        recommendations_ko.push(format!(
            "허용 리전 제한 정책이 적용되어 있습니다. 다음 리전 중에서 선택하세요: {}",
            locs.join(", ")
        ));
    }
    if tag_or_naming_restricted {
        if required_tags_set.is_empty() {
            recommendations.push(String::from(
                "Tag or naming convention policy detected; configure Resource tags or custom naming options before deployment.",
            ));
            recommendations_ko.push(String::from(
                "필수 태그 또는 네이밍 규칙 정책이 감지되었습니다. 배포 전 '리소스 태그' 또는 커스텀 네이밍 옵션을 확인하세요.",
            ));
        } else {
            let tag_list: Vec<String> = required_tags_set.iter().cloned().collect();
            let joined = tag_list.join(", ");
            recommendations.push(format!(
                "Required Azure tag policy detected ({joined}); enter matching key=value tags in Step 2 (Resource tags) before deployment (note: AKS managed MC_* node RG may require policy exemption)."
            ));
            recommendations_ko.push(format!(
                "필수 Azure 태그 정책이 감지되었습니다 ({joined}). 배포 전 2단계 '리소스 태그'에 key=value 형식으로 입력하세요(참고: AKS 관리형 MC_* 노드 RG는 별도 정책 예외가 필요할 수 있음)."
            ));
        }
    }

    ReadOnlyPolicyInspection {
        status: String::from("measured"),
        total_assignments_scanned: items.len(),
        public_network_access_restricted: public_net_restricted,
        shared_key_or_dataplane_restricted: shared_key_restricted,
        https_only_storage_mandated,
        storage_default_deny_mandated,
        local_auth_disabled_mandated,
        subnet_nsg_mandated,
        https_ingress_only_mandated,
        aks_local_accounts_disabled,
        allowed_locations_restricted,
        allowed_locations: allowed_locations_set.into_iter().collect(),
        private_endpoint_mandated,
        tag_or_naming_restricted,
        required_tags: required_tags_set.into_iter().collect(),
        constraints,
        recommendations,
        recommendations_ko,
        error: None,
    }
}

async fn run_policy_assignment_list(
    subscription_id: &str,
    resource_group: Option<&str>,
) -> Result<Value, String> {
    let mut args = vec![
        String::from("policy"),
        String::from("assignment"),
        String::from("list"),
        String::from("--subscription"),
        subscription_id.to_string(),
        String::from("--disable-scope-strict-match"),
        String::from("-o"),
        String::from("json"),
    ];
    if let Some(rg) = resource_group.map(str::trim).filter(|s| !s.is_empty()) {
        args.push(String::from("--resource-group"));
        args.push(rg.to_string());
    }

    let mut cmd = Command::new("az");
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = match tokio::time::timeout(
        Duration::from_secs(POLICY_PROBE_TIMEOUT_SECS),
        cmd.output(),
    )
    .await
    {
        Ok(Ok(out)) => out,
        Ok(Err(err)) => return Err(format!("az_policy_exec_error: {err}")),
        Err(_) => return Err(String::from("az_policy_probe_timeout")),
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("AuthorizationFailed") || stderr.contains("403") {
            return Err(String::from("policy_assignments_read_forbidden"));
        }
        return Err(String::from("az_policy_assignment_list_failed"));
    }

    serde_json::from_slice::<Value>(&output.stdout)
        .map_err(|_| String::from("az_policy_json_parse_failed"))
}

/// Runs a bounded, strictly read-only `az policy assignment list` probe against the target
/// subscription (and optional resource group). Never creates or modifies any Azure resource.
/// If an RG-scoped query fails (e.g., target RG does not exist yet), falls back to subscription scope.
pub async fn probe_readonly_policy_assignments(
    subscription_id: &str,
    resource_group: Option<&str>,
) -> ReadOnlyPolicyInspection {
    let clean_rg = resource_group.map(str::trim).filter(|s| !s.is_empty());
    match run_policy_assignment_list(subscription_id, clean_rg).await {
        Ok(val) => inspect_policy_assignments_from_json(&val),
        Err(err) if clean_rg.is_some() && err != "policy_assignments_read_forbidden" => {
            match run_policy_assignment_list(subscription_id, None).await {
                Ok(val) => inspect_policy_assignments_from_json(&val),
                Err(sub_err) => ReadOnlyPolicyInspection::not_measured(&sub_err),
            }
        }
        Err(err) => ReadOnlyPolicyInspection::not_measured(&err),
    }
}

/// Applies deterministic, zero-surprise Azure Policy CLI overrides derived from the
/// read-only policy preflight scan when deploying `deploy-console-azure.sh`.
pub fn apply_policy_inspection_argv_overrides(
    argv: &mut Vec<String>,
    runtime_platform: &str,
    database_placement: &str,
    policy: Option<&ReadOnlyPolicyInspection>,
) {
    let Some(pol) = policy else {
        return;
    };
    if pol.status != "measured" {
        return;
    }
    if pol.https_only_storage_mandated
        && runtime_platform == "container-apps"
        && matches!(database_placement, "postgres-aca" | "self-hosted")
        && !argv.iter().any(|a| a == "--storage-type")
    {
        argv.push(String::from("--storage-type"));
        argv.push(String::from("AzureFile"));
    }
    if pol.aks_local_accounts_disabled
        && runtime_platform == "aks"
        && !argv.iter().any(|a| a == "--aks-disable-local-accounts")
    {
        argv.push(String::from("--aks-disable-local-accounts"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn readonly_policy_inspector_detects_private_endpoint_shared_key_and_allowed_locations() {
        let raw = json!([
            {
                "name": "deny-public-network-access",
                "displayName": "Storage accounts should disable public network access",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
            },
            {
                "name": "enforce-pe-kv",
                "displayName": "Key Vault should use Private Endpoint",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-prod"
            },
            {
                "name": "deny-shared-key",
                "displayName": "Storage accounts should prevent shared key access",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
            },
            {
                "name": "allowed-regions",
                "displayName": "Allowed locations",
                "enforcementMode": "Default",
                "scope": "/providers/Microsoft.Management/managementGroups/mg-corp",
                "parameters": {
                    "listOfAllowedLocations": {
                        "value": ["koreacentral", "koreasouth"]
                    }
                }
            },
            {
                "name": "ignored-disabled-policy",
                "displayName": "Disable public network access (audit only)",
                "enforcementMode": "DoNotEnforce",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
            }
        ]);

        let report = inspect_policy_assignments_from_json(&raw);
        assert_eq!(report.status, "measured");
        assert_eq!(report.total_assignments_scanned, 5);
        assert!(report.public_network_access_restricted);
        assert!(report.private_endpoint_mandated);
        assert!(report.shared_key_or_dataplane_restricted);
        assert!(report.allowed_locations_restricted);
        assert_eq!(report.allowed_locations, vec!["koreacentral", "koreasouth"]);
        assert_eq!(report.constraints.len(), 4);
        assert!(report.recommendations.len() >= 3);
    }

    #[test]
    fn readonly_policy_inspector_extracts_required_tags_from_builtin_and_korean_policies() {
        let raw = json!([
            {
                "name": "require-rg-env-tag",
                "displayName": "Require a tag on resource groups",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001",
                "parameters": {
                    "tagName": { "value": "env" }
                }
            },
            {
                "name": "require-rg-service-tag-ko",
                "displayName": "리소스 그룹에 service 태그 필수",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
            },
            {
                "name": "9eb3494ab7a9459bb937e555",
                "displayName": "Tag 입력 필수 = \"owner\", 값 입력 필수 = \"담당자 Name\" to Resourcegroups",
                "enforcementMode": "Default",
                "scope": "/providers/Microsoft.Management/managementGroups/mg-root",
                "parameters": {}
            }
        ]);
        let report = inspect_policy_assignments_from_json(&raw);
        assert_eq!(report.status, "measured");
        assert!(report.tag_or_naming_restricted);
        assert_eq!(report.required_tags, vec!["env", "owner", "service"]);
        assert!(report.recommendations.iter().any(|r| r.contains("env, owner, service")));
        assert!(report.recommendations_ko.iter().any(|r| r.contains("env, owner, service")));
    }

    #[test]
    fn readonly_policy_inspector_detects_builtin_guids_and_multi_category_initiatives() {
        let raw = json!([
            {
                "name": "corp-lz-initiative",
                "displayName": "Enterprise Landing Zone Public Network Access & Tag Initiative",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001",
                "parameters": {
                    "tagName": { "value": "costcenter" },
                    "effect": { "value": "Deny" }
                }
            },
            {
                "name": "guid-only-https-storage",
                "displayName": "AZ-SEC-001",
                "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/404c3081-a854-4457-ae30-26a93ef643f9",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001",
                "parameters": { "effect": { "value": "Deny" } }
            },
            {
                "name": "guid-only-subnet-nsg",
                "displayName": "AZ-NET-002",
                "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/e71308d3-144b-4262-b144-efdc3cc90517",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
            },
            {
                "name": "guid-only-aks-local-accounts",
                "displayName": "AZ-AKS-003",
                "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/1a5b4dca-0b6f-4cf5-907c-56316bc1bf3d",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
            },
            {
                "name": "disabled-effect-assignment",
                "displayName": "Storage defaultAction Deny (disabled)",
                "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/2a1a9cdf-e04d-429a-8416-3bfb72a1b26f",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001",
                "parameters": { "effect": { "value": "Disabled" } }
            }
        ]);
        let report = inspect_policy_assignments_from_json(&raw);
        assert_eq!(report.status, "measured");
        assert!(report.public_network_access_restricted);
        assert!(report.tag_or_naming_restricted);
        assert_eq!(report.required_tags, vec!["costcenter"]);
        assert!(report.https_only_storage_mandated);
        assert!(report.subnet_nsg_mandated);
        assert!(report.aks_local_accounts_disabled);
        assert!(report.local_auth_disabled_mandated);
        assert!(!report.storage_default_deny_mandated, "Disabled effect assignment must be skipped");
        assert!(report.has_any_constraint());
        assert_eq!(
            report
                .constraints
                .iter()
                .find(|c| c.assignment_name == "guid-only-https-storage")
                .and_then(|c| c.effect.as_deref()),
            Some("Deny")
        );
    }
}
