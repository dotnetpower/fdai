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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadOnlyPolicyInspection {
    /// `"measured"` | `"not_measured"`
    pub status: String,
    pub total_assignments_scanned: usize,
    pub public_network_access_restricted: bool,
    pub shared_key_or_dataplane_restricted: bool,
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

        let hay = format!("{} {} {}", name, display, desc).to_ascii_lowercase();
        let hay_raw = format!("{} {} {}", name, display, desc);
        let mut matched_cat: Option<&'static str> = None;

        if hay.contains("public network access")
            || hay.contains("publicnetworkaccess")
            || hay.contains("disable public")
            || hay.contains("disallow public")
            || hay.contains("no public ip")
        {
            public_net_restricted = true;
            matched_cat = Some("public_network_access_disabled");
        }
        if hay.contains("private endpoint") || hay.contains("private link") || hay.contains("privatelink") {
            private_endpoint_mandated = true;
            if matched_cat.is_none() {
                matched_cat = Some("private_endpoint_mandated");
            }
        }
        if hay.contains("shared key")
            || hay.contains("allowsharedkeyaccess")
            || hay.contains("local authentication")
            || hay.contains("disablelocalaccounts")
            || hay.contains("key vault") && hay.contains("firewall")
        {
            shared_key_restricted = true;
            if matched_cat.is_none() {
                matched_cat = Some("dataplane_auth_or_shared_key_restricted");
            }
        }
        if (found_param_tag
            || hay.contains("require a tag")
            || hay.contains("required tag")
            || hay.contains("mandatory tag")
            || hay.contains("tag on resource")
            || hay_raw.contains("태그")
            || hay.contains("naming convention")
            || hay.contains("naming policy"))
            && matched_cat.is_none()
        {
            tag_or_naming_restricted = true;
            matched_cat = Some("tag_or_naming_policy");
            for k in crate::hub_bootstrap_tags::extract_tag_keys_from_text(&hay_raw) {
                required_tags_set.insert(k);
            }
        }

        if let Some(cat) = matched_cat {
            if constraints.len() < 32 {
                constraints.push(PolicyConstraintHit {
                    category: cat.to_string(),
                    assignment_name: name.chars().take(80).collect(),
                    display_name: display.chars().take(120).collect(),
                    enforcement_mode: enforcement.to_string(),
                    scope_kind: scope_kind.to_string(),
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
    if shared_key_restricted {
        recommendations.push(String::from(
            "Shared Key / local auth restriction detected; ensure Managed Identity (UAMI) auth is enabled for Storage, Key Vault, ACR, and AKS.",
        ));
        recommendations_ko.push(String::from(
            "Shared Key 또는 로컬 인증 차단 정책이 감지되었습니다. Storage·Key Vault·ACR·AKS에서 관리 ID(UAMI) 기반 인증을 사용하세요.",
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
                "Required Azure tag policy detected ({joined}); enter matching key=value tags in Step 2 (Resource tags) before deployment."
            ));
            recommendations_ko.push(format!(
                "필수 Azure 태그 정책이 감지되었습니다 ({joined}). 배포 전 2단계 '리소스 태그'에 key=value 형식으로 입력하세요."
            ));
        }
    }

    ReadOnlyPolicyInspection {
        status: String::from("measured"),
        total_assignments_scanned: items.len(),
        public_network_access_restricted: public_net_restricted,
        shared_key_or_dataplane_restricted: shared_key_restricted,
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

/// Runs a bounded, strictly read-only `az policy assignment list` probe against the target
/// subscription (and optional resource group). Never creates or modifies any Azure resource.
pub async fn probe_readonly_policy_assignments(
    subscription_id: &str,
    resource_group: Option<&str>,
) -> ReadOnlyPolicyInspection {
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
        Ok(Err(err)) => {
            return ReadOnlyPolicyInspection::not_measured(&format!("az_policy_exec_error: {err}"));
        }
        Err(_) => {
            return ReadOnlyPolicyInspection::not_measured("az_policy_probe_timeout");
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = if stderr.contains("AuthorizationFailed") || stderr.contains("403") {
            "policy_assignments_read_forbidden"
        } else {
            "az_policy_assignment_list_failed"
        };
        return ReadOnlyPolicyInspection::not_measured(reason);
    }

    match serde_json::from_slice::<Value>(&output.stdout) {
        Ok(val) => inspect_policy_assignments_from_json(&val),
        Err(_) => ReadOnlyPolicyInspection::not_measured("az_policy_json_parse_failed"),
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
            }
        ]);
        let report = inspect_policy_assignments_from_json(&raw);
        assert_eq!(report.status, "measured");
        assert!(report.tag_or_naming_restricted);
        assert_eq!(report.required_tags, vec!["env", "service"]);
        assert!(report.recommendations.iter().any(|r| r.contains("env, service")));
        assert!(report.recommendations_ko.iter().any(|r| r.contains("env, service")));
    }
}
