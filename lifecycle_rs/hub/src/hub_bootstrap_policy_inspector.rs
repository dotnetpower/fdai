//! Read-only Azure Policy Inspector (zero-mutation preflight).
//!
//! Replaces write-based throwaway resource probes for restricted / RG-scoped enterprise customers
//! by inspecting `Microsoft.Authorization/policyAssignments` (and parameters/display names) in
//! strictly read-only mode to surface Private Endpoint mandates, Public Network Access denials,
//! Shared Key restrictions, Allowed Locations, and Deny/Tag policies before deployment or discovery.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const POLICY_PROBE_TIMEOUT_SECS: u64 = 12;
const POLICY_DEF_FETCH_TIMEOUT_SECS: u64 = 5;
const POLICY_DEF_FETCH_MAX: usize = 8;
const ARM_VALIDATE_TIMEOUT_SECS: u64 = 12;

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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub allowed_tag_values: BTreeMap<String, Vec<String>>,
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
            allowed_tag_values: BTreeMap::new(),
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
    let mut allowed_tag_values: BTreeMap<String, Vec<String>> = BTreeMap::new();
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
        let is_non_blocking_effect = effect_val.as_deref().is_some_and(|e| {
            let el = e.to_ascii_lowercase();
            matches!(
                el.as_str(),
                "audit" | "auditifnotexists" | "modify" | "append" | "deployifnotexists"
            )
        });

        // Extract allowed locations if present in parameters (intersect across multiple assignments)
        if !is_non_blocking_effect {
            if let Some(locs) = params
                .and_then(|p| {
                    p.get("listOfAllowedLocations")
                        .or_else(|| p.get("allowedLocations"))
                })
                .and_then(|v| v.get("value"))
                .and_then(Value::as_array)
            {
                let mut item_locs: BTreeSet<String> = BTreeSet::new();
                for loc in locs {
                    if let Some(s) = loc.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        item_locs.insert(s.to_ascii_lowercase());
                    }
                }
                if !item_locs.is_empty() {
                    if !allowed_locations_restricted {
                        allowed_locations_set = item_locs;
                    } else {
                        let intersected: BTreeSet<String> = allowed_locations_set
                            .intersection(&item_locs)
                            .cloned()
                            .collect();
                        if !intersected.is_empty() {
                            allowed_locations_set = intersected;
                        }
                    }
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
        }

        // Extract required tag key names (and allowed values if parameterized) from Azure Policy parameters
        let mut found_param_tag = false;
        let mut item_tag_keys: Vec<String> = Vec::new();
        let mut item_tag_vals: Vec<String> = Vec::new();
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
                                    item_tag_keys.push(t.to_string());
                                    found_param_tag = true;
                                }
                            }
                        } else if let Some(arr) = raw_val.as_array() {
                            for elem in arr {
                                if let Some(t) = elem.as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 64) {
                                    required_tags_set.insert(t.to_string());
                                    item_tag_keys.push(t.to_string());
                                    found_param_tag = true;
                                }
                            }
                        }
                    }
                } else if pkey_low == "tagvalue"
                    || pkey_low == "tagvalues"
                    || pkey_low == "allowedtagvalues"
                    || pkey_low == "listofallowedtagvalues"
                    || pkey_low == "allowedvalues"
                {
                    if let Some(raw_val) = pval.get("value") {
                        if let Some(s) = raw_val.as_str() {
                            let t = s.trim();
                            if !t.is_empty() && t.len() <= 128 {
                                item_tag_vals.push(t.to_string());
                            }
                        } else if let Some(arr) = raw_val.as_array() {
                            for elem in arr {
                                if let Some(t) = elem.as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 128) {
                                    item_tag_vals.push(t.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        if item_tag_keys.len() == 1 && !item_tag_vals.is_empty() {
            merge_allowed_values(&mut allowed_tag_values, &item_tag_keys[0], &item_tag_vals);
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

        if !is_non_blocking_effect
            && (is_builtin_pna
                || hay.contains("public network access")
                || hay.contains("publicnetworkaccess")
                || hay.contains("disable public")
                || hay.contains("disallow public")
                || hay.contains("no public ip"))
        {
            public_net_restricted = true;
            matched_cats.push("public_network_access_disabled");
        }
        if !is_non_blocking_effect
            && (hay.contains("private endpoint")
                || hay.contains("private link")
                || hay.contains("privatelink"))
        {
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

    let mut out = ReadOnlyPolicyInspection {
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
        allowed_tag_values,
        constraints,
        recommendations,
        recommendations_ko,
        error: None,
    };
    refresh_tag_recommendations(&mut out);
    out
}

fn merge_allowed_values(
    map: &mut BTreeMap<String, Vec<String>>,
    key: &str,
    values: &[String],
) {
    let k = key.trim();
    if k.is_empty() || values.is_empty() {
        return;
    }
    let existing_key = map
        .keys()
        .find(|ek| ek.eq_ignore_ascii_case(k))
        .cloned()
        .unwrap_or_else(|| k.to_string());
    let entry = map.entry(existing_key).or_default();
    for val in values {
        let v = val.trim();
        if !v.is_empty()
            && v.len() <= 128
            && !entry.iter().any(|e| e.eq_ignore_ascii_case(v))
            && entry.len() < 32
        {
            entry.push(v.to_string());
        }
    }
}

fn refresh_tag_recommendations(ins: &mut ReadOnlyPolicyInspection) {
    if !ins.tag_or_naming_restricted {
        return;
    }
    ins.recommendations
        .retain(|r| !r.starts_with("Required Azure tag policy detected") && !r.starts_with("Tag or naming convention policy detected"));
    ins.recommendations_ko
        .retain(|r| !r.starts_with("필수 Azure 태그 정책이 감지되었습니다") && !r.starts_with("필수 태그 또는 네이밍 규칙 정책이 감지되었습니다"));

    if ins.required_tags.is_empty() && ins.allowed_tag_values.is_empty() {
        ins.recommendations.push(String::from(
            "Tag or naming convention policy detected; configure Resource tags or custom naming options before deployment.",
        ));
        ins.recommendations_ko.push(String::from(
            "필수 태그 또는 네이밍 규칙 정책이 감지되었습니다. 배포 전 '리소스 태그' 또는 커스텀 네이밍 옵션을 확인하세요.",
        ));
        return;
    }

    let mut tag_parts_en = Vec::new();
    let mut tag_parts_ko = Vec::new();
    let mut keys: Vec<String> = ins.required_tags.clone();
    for k in ins.allowed_tag_values.keys() {
        if !keys.iter().any(|ek| ek.eq_ignore_ascii_case(k)) {
            keys.push(k.clone());
        }
    }
    for k in &keys {
        if let Some((_, vals)) = ins
            .allowed_tag_values
            .iter()
            .find(|(ak, _)| ak.eq_ignore_ascii_case(k))
        {
            if !vals.is_empty() {
                tag_parts_en.push(format!("{k} in [{}]", vals.join(", ")));
                tag_parts_ko.push(format!("{k} 허용값: [{}]", vals.join(", ")));
                continue;
            }
        }
        tag_parts_en.push(k.clone());
        tag_parts_ko.push(k.clone());
    }
    let sep = if ins.allowed_tag_values.is_empty() { ", " } else { "; " };
    ins.recommendations.push(format!(
        "Required Azure tag policy detected ({}); enter matching key=value tags in Step 2 (Resource tags) before deployment (note: AKS managed MC_* node RG may require policy exemption).",
        tag_parts_en.join(sep)
    ));
    ins.recommendations_ko.push(format!(
        "필수 Azure 태그 정책이 감지되었습니다 ({}). 배포 전 2단계 '리소스 태그'에 정책 조건에 맞는 key=value 형식으로 입력하세요(참고: AKS 관리형 MC_* 노드 RG는 별도 정책 예외가 필요할 수 있음).",
        tag_parts_ko.join(sep)
    ));
}

fn resolve_policy_param_value(
    raw: &Value,
    assignment_params: Option<&Value>,
    def_params: Option<&Value>,
) -> Option<Value> {
    if let Some(s) = raw.as_str().map(str::trim) {
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("[parameters('") && lower.ends_with("')]") {
            let inner = &s["[parameters('".len()..s.len() - "')]".len()];
            if let Some(v) = assignment_params
                .and_then(Value::as_object)
                .and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(inner)))
                .and_then(|(_, v)| v.get("value"))
            {
                return Some(v.clone());
            }
            if let Some(v) = def_params
                .and_then(Value::as_object)
                .and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(inner)))
                .and_then(|(_, v)| v.get("defaultValue"))
            {
                return Some(v.clone());
            }
            return None;
        }
    }
    Some(raw.clone())
}

fn extract_tag_key_from_policy_field(
    field: &str,
    assignment_params: Option<&Value>,
    def_params: Option<&Value>,
) -> Option<String> {
    let f = field.trim();
    let lower = f.to_ascii_lowercase();
    if lower.starts_with("[concat('tags[',") || lower.starts_with("[concat(\"tags[\",") {
        // e.g. [concat('tags[', parameters('tagName'), ']')]
        if let Some(p_start) = lower.find("parameters('") {
            let rest = &f[p_start + "parameters('".len()..];
            if let Some(p_end) = rest.find("')") {
                let pname = &rest[..p_end];
                let expr = Value::String(format!("[parameters('{pname}')]"));
                if let Some(Value::String(resolved)) =
                    resolve_policy_param_value(&expr, assignment_params, def_params)
                {
                    let clean = resolved.trim();
                    if !clean.is_empty() && clean.len() <= 64 {
                        return Some(clean.to_string());
                    }
                }
            }
        }
        return None;
    }
    if lower.starts_with("tags[") && f.ends_with(']') {
        let inner = f[5..f.len() - 1].trim();
        let inner = inner
            .trim_matches('\'')
            .trim_matches('"')
            .trim();
        if !inner.is_empty() && inner.len() <= 64 {
            return Some(inner.to_string());
        }
    }
    if let Some(rest) = f.strip_prefix("tags.").or_else(|| f.strip_prefix("Tags.")) {
        let clean = rest.trim();
        if !clean.is_empty() && clean.len() <= 64 && !clean.contains('.') {
            return Some(clean.to_string());
        }
    }
    None
}

fn collect_string_values(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        out.push(s.to_string());
    } else if let Some(arr) = v.as_array() {
        for item in arr {
            if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                out.push(s.to_string());
            }
        }
    }
    out
}

/// Inspects a fetched Azure Policy Definition JSON (`properties.policyRule`) in strictly
/// read-only mode to extract required tag keys and allowed tag values for Deny rules.
pub fn merge_policy_definition_rule_into_inspection(
    inspection: &mut ReadOnlyPolicyInspection,
    def_json: &Value,
    assignment_params: Option<&Value>,
) {
    let props = def_json.get("properties").unwrap_or(def_json);
    let Some(rule) = props.get("policyRule") else {
        return;
    };
    let def_params = props.get("parameters");

    // Only enforce rules whose effect is Deny (or unspecified); skip Audit / Modify / Disabled.
    if let Some(then_effect) = rule.pointer("/then/effect") {
        let resolved_effect = resolve_policy_param_value(then_effect, assignment_params, def_params)
            .and_then(|v| v.as_str().map(|s| s.trim().to_ascii_lowercase()));
        if let Some(eff) = resolved_effect {
            if eff != "deny" {
                return;
            }
        }
    }

    let Some(if_clause) = rule.get("if") else {
        return;
    };

    let mut req_keys: BTreeSet<String> = inspection.required_tags.iter().cloned().collect();
    let mut found_any = false;

    fn walk_rule(
        node: &Value,
        negated: bool,
        assignment_params: Option<&Value>,
        def_params: Option<&Value>,
        req_keys: &mut BTreeSet<String>,
        allowed_map: &mut BTreeMap<String, Vec<String>>,
        found_any: &mut bool,
    ) {
        let Some(obj) = node.as_object() else {
            return;
        };
        if let Some(inner_not) = obj.get("not") {
            walk_rule(
                inner_not,
                !negated,
                assignment_params,
                def_params,
                req_keys,
                allowed_map,
                found_any,
            );
        }
        for group_key in ["allOf", "anyOf"] {
            if let Some(arr) = obj.get(group_key).and_then(Value::as_array) {
                for child in arr {
                    walk_rule(
                        child,
                        negated,
                        assignment_params,
                        def_params,
                        req_keys,
                        allowed_map,
                        found_any,
                    );
                }
            }
        }
        if let Some(field) = obj.get("field").and_then(Value::as_str) {
            if let Some(tag_key) =
                extract_tag_key_from_policy_field(field, assignment_params, def_params)
            {
                // `exists: false` (non-negated) or `exists: true` (negated) => tag is required
                if let Some(ex) = obj.get("exists") {
                    let is_false = ex.as_bool() == Some(false)
                        || ex
                            .as_str()
                            .is_some_and(|s| s.trim().eq_ignore_ascii_case("false"));
                    let is_true = ex.as_bool() == Some(true)
                        || ex
                            .as_str()
                            .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"));
                    if (!negated && is_false) || (negated && is_true) {
                        if !req_keys.iter().any(|k| k.eq_ignore_ascii_case(&tag_key)) {
                            req_keys.insert(tag_key.clone());
                        }
                        *found_any = true;
                    }
                }
                // `notIn` (non-negated) or `in` (negated) => tag must be in allowed list
                let list_op = if negated { obj.get("in") } else { obj.get("notIn") };
                if let Some(raw_list) = list_op {
                    if let Some(resolved) =
                        resolve_policy_param_value(raw_list, assignment_params, def_params)
                    {
                        let vals = collect_string_values(&resolved);
                        if !vals.is_empty() {
                            if !req_keys.iter().any(|k| k.eq_ignore_ascii_case(&tag_key)) {
                                req_keys.insert(tag_key.clone());
                            }
                            merge_allowed_values(allowed_map, &tag_key, &vals);
                            *found_any = true;
                        }
                    }
                }
                // `notEquals` (non-negated) or `equals` (negated) => tag must equal allowed value
                let eq_op = if negated {
                    obj.get("equals")
                } else {
                    obj.get("notEquals")
                };
                if let Some(raw_eq) = eq_op {
                    if let Some(resolved) =
                        resolve_policy_param_value(raw_eq, assignment_params, def_params)
                    {
                        let vals = collect_string_values(&resolved);
                        if !vals.is_empty() {
                            if !req_keys.iter().any(|k| k.eq_ignore_ascii_case(&tag_key)) {
                                req_keys.insert(tag_key.clone());
                            }
                            merge_allowed_values(allowed_map, &tag_key, &vals);
                            *found_any = true;
                        }
                    }
                }
            }
        }
    }

    walk_rule(
        if_clause,
        false,
        assignment_params,
        def_params,
        &mut req_keys,
        &mut inspection.allowed_tag_values,
        &mut found_any,
    );

    if found_any {
        inspection.tag_or_naming_restricted = true;
        inspection.required_tags = req_keys.into_iter().collect();
        refresh_tag_recommendations(inspection);
    }
}

fn collect_tag_policy_definition_targets(raw: &Value) -> Vec<(String, Option<Value>)> {
    let Some(items) = raw.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for item in items.iter().take(512) {
        let enforcement = item
            .get("enforcementMode")
            .or_else(|| item.pointer("/properties/enforcementMode"))
            .and_then(Value::as_str)
            .unwrap_or("Default");
        if enforcement.eq_ignore_ascii_case("DoNotEnforce") {
            continue;
        }
        let Some(def_id) = item
            .get("policyDefinitionId")
            .or_else(|| item.pointer("/properties/policyDefinitionId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| s.starts_with('/') && !s.contains('?') && !s.contains('#'))
        else {
            continue;
        };
        let def_id_low = def_id.to_ascii_lowercase();
        if !def_id_low.contains("/microsoft.authorization/policydefinitions/") {
            continue;
        }
        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
        let display = item
            .get("displayName")
            .or_else(|| item.pointer("/properties/displayName"))
            .and_then(Value::as_str)
            .unwrap_or(name);
        let desc = item
            .get("description")
            .or_else(|| item.pointer("/properties/description"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let hay_raw = format!("{name} {display} {desc}");
        let hay_low = hay_raw.to_ascii_lowercase();
        let is_custom = def_id_low.starts_with("/providers/microsoft.management/managementgroups/")
            || def_id_low.starts_with("/subscriptions/");
        let looks_like_tag_policy = hay_raw.contains("태그")
            || hay_low.contains("tag")
            || hay_low.contains("naming");
        if !(looks_like_tag_policy || is_custom) {
            continue;
        }
        let params = item
            .get("parameters")
            .or_else(|| item.pointer("/properties/parameters"))
            .cloned();
        let params_sig = params.as_ref().map(|p| p.to_string()).unwrap_or_default();
        let dedup_key = format!("{def_id_low}|{params_sig}");
        if seen.insert(dedup_key) {
            out.push((def_id.to_string(), params));
            if out.len() >= POLICY_DEF_FETCH_MAX {
                break;
            }
        }
    }
    out
}

async fn fetch_policy_definition_readonly(def_id: &str) -> Option<Value> {
    let url = format!("https://management.azure.com{def_id}?api-version=2021-06-01");
    let mut cmd = Command::new("az");
    cmd.args(["rest", "--method", "get", "--url", &url, "-o", "json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(
        Duration::from_secs(POLICY_DEF_FETCH_TIMEOUT_SECS),
        cmd.output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice::<Value>(&output.stdout).ok()
}

/// Evaluates a deployment plan's effective tags, region, and network access mode against a
/// measured read-only Azure Policy inspection. Returns a structured `FailureClassification`
/// when a blocking Azure Policy conflict is detected before live apply.
#[must_use]
pub fn evaluate_plan_against_policy(
    region: &str,
    deployment_mode: &str,
    install_target: &str,
    network_access_mode: &str,
    resource_tags: &BTreeMap<String, String>,
    pol: &ReadOnlyPolicyInspection,
) -> Option<crate::hub_bootstrap_exec::FailureClassification> {
    if pol.status != "measured" {
        return None;
    }
    let layer = if install_target == "lifecycle-hub" {
        "ops-bootstrap"
    } else {
        "control-plane"
    };
    let base_tags = crate::hub_bootstrap_tags::fdai_base_tags(deployment_mode, region, layer);
    let effective_tags = crate::hub_bootstrap_tags::merge_fdai_base_tags(
        &base_tags,
        Some(resource_tags),
    )
    .unwrap_or_else(|_| resource_tags.clone());

    let find_tag_val = |key: &str| -> Option<&str> {
        effective_tags
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    };

    // 1. Check required tags & allowed tag value constraints.
    let mut missing_or_invalid_keys: Vec<String> = Vec::new();
    let mut conflict_allowed: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut detail_en_parts: Vec<String> = Vec::new();
    let mut detail_ko_parts: Vec<String> = Vec::new();

    for req_key in &pol.required_tags {
        let cur = find_tag_val(req_key);
        let allowed = pol
            .allowed_tag_values
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(req_key))
            .map(|(_, v)| v.as_slice());
        match (cur, allowed) {
            (None, Some(vals)) if !vals.is_empty() => {
                missing_or_invalid_keys.push(req_key.clone());
                conflict_allowed.insert(req_key.clone(), vals.to_vec());
                detail_en_parts.push(format!(
                    "required tag '{req_key}' is missing (allowed: {})",
                    vals.join(", ")
                ));
                detail_ko_parts.push(format!(
                    "필수 태그 '{req_key}'가 누락되었습니다 (허용 값: {})",
                    vals.join(", ")
                ));
            }
            (None, _) => {
                missing_or_invalid_keys.push(req_key.clone());
                detail_en_parts.push(format!("required tag '{req_key}' is missing"));
                detail_ko_parts.push(format!("필수 태그 '{req_key}'가 누락되었습니다"));
            }
            (Some(val), Some(vals))
                if !vals.is_empty() && !vals.iter().any(|a| a.eq_ignore_ascii_case(val)) =>
            {
                missing_or_invalid_keys.push(req_key.clone());
                conflict_allowed.insert(req_key.clone(), vals.to_vec());
                detail_en_parts.push(format!(
                    "'{req_key}' value '{val}' is not allowed (allowed: {})",
                    vals.join(", ")
                ));
                detail_ko_parts.push(format!(
                    "'{req_key}' 값 '{val}'은(는) 허용되지 않습니다 (허용 값: {})",
                    vals.join(", ")
                ));
            }
            _ => {}
        }
    }
    for (k, vals) in &pol.allowed_tag_values {
        if missing_or_invalid_keys
            .iter()
            .any(|mk| mk.eq_ignore_ascii_case(k))
        {
            continue;
        }
        if vals.is_empty() {
            continue;
        }
        match find_tag_val(k) {
            None => {
                missing_or_invalid_keys.push(k.clone());
                conflict_allowed.insert(k.clone(), vals.clone());
                detail_en_parts.push(format!(
                    "required tag '{k}' is missing (allowed: {})",
                    vals.join(", ")
                ));
                detail_ko_parts.push(format!(
                    "필수 태그 '{k}'가 누락되었습니다 (허용 값: {})",
                    vals.join(", ")
                ));
            }
            Some(val) if !vals.iter().any(|a| a.eq_ignore_ascii_case(val)) => {
                missing_or_invalid_keys.push(k.clone());
                conflict_allowed.insert(k.clone(), vals.clone());
                detail_en_parts.push(format!(
                    "'{k}' value '{val}' is not allowed (allowed: {})",
                    vals.join(", ")
                ));
                detail_ko_parts.push(format!(
                    "'{k}' 값 '{val}'은(는) 허용되지 않습니다 (허용 값: {})",
                    vals.join(", ")
                ));
            }
            _ => {}
        }
    }

    if !missing_or_invalid_keys.is_empty() {
        let joined = missing_or_invalid_keys.join(", ");
        let detail_summary = detail_en_parts.join("; ");
        return Some(crate::hub_bootstrap_exec::FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: true,
            is_handoff: false,
            remediation: format!(
                "Dry-run Azure Policy preflight detected a tag conflict ({joined}): {}. Select a policy-allowed value below (or update/exempt the Azure Policy) and click Apply & Continue to re-verify.",
                detail_en_parts.join("; ")
            ),
            remediation_ko: format!(
                "드라이런 Azure Policy 사전 검증에서 태그 정책 충돌이 감지되었습니다 ({joined}): {}. 아래에서 정책 허용 값을 선택하거나 수정한 뒤 '변경 적용 후 이어서 진행'을 누르세요(또는 Azure Policy에서 해당 값을 허용하도록 변경 후 재시도).",
                detail_ko_parts.join("; ")
            ),
            error_detail: Some(format!("Dry-run Azure Policy preflight: {detail_summary}")),
            missing_tags: missing_or_invalid_keys,
            allowed_tag_values: conflict_allowed,
            ..Default::default()
        });
    }

    // 2. Check allowed locations conflict.
    if pol.allowed_locations_restricted
        && !pol.allowed_locations.is_empty()
        && !pol
            .allowed_locations
            .iter()
            .any(|loc| loc.eq_ignore_ascii_case(region))
    {
        let locs = pol.allowed_locations.join(", ");
        return Some(crate::hub_bootstrap_exec::FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: true,
            is_handoff: false,
            remediation: format!(
                "Dry-run Azure Policy preflight detected that region '{region}' is disallowed (allowed: {locs}). Select an allowed region below and click Apply & Continue to re-verify."
            ),
            remediation_ko: format!(
                "드라이런 Azure Policy 사전 검증에서 선택한 리전 '{region}'이(가) 허용 리전({locs})에 포함되지 않음이 감지되었습니다. 아래에서 허용 리전을 선택한 뒤 '변경 적용 후 이어서 진행'을 누르세요."
            ),
            error_detail: Some(format!(
                "Dry-run Azure Policy preflight: region '{region}' not in allowed locations [{locs}]"
            )),
            allowed_locations: pol.allowed_locations.clone(),
            ..Default::default()
        });
    }

    // 3. Check public network access restriction when public mode is selected.
    if (pol.public_network_access_restricted || pol.private_endpoint_mandated)
        && network_access_mode.eq_ignore_ascii_case("public")
    {
        return Some(crate::hub_bootstrap_exec::FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: true,
            is_handoff: false,
            remediation: String::from(
                "Dry-run Azure Policy preflight detected a Public Network Access / Private Endpoint policy while Network Mode is 'public'. Switch to 'private-backends' or 'full-private' below and click Apply & Continue to re-verify.",
            ),
            remediation_ko: String::from(
                "드라이런 Azure Policy 사전 검증에서 Public Network Access 차단/Private Endpoint 필수 정책이 감지되었으나 현재 네트워크 모드가 'public'입니다. 아래에서 'private-backends' 또는 'full-private'로 변경한 뒤 '변경 적용 후 이어서 진행'을 누르세요.",
            ),
            error_detail: Some(String::from(
                "Dry-run Azure Policy preflight: public network access restricted by Azure Policy",
            )),
            recommended_network_mode: Some(String::from("private-backends")),
            ..Default::default()
        });
    }

    None
}

/// Strictly zero-mutation ARM subscription validation (`az deployment sub validate`) against
/// a minimal Resource Group template with the exact target name, region, and effective tags.
/// Catches opaque Management Group custom policies and Policy Initiatives before live apply.
/// Silently returns `None` if the caller lacks subscription validate permission or on non-policy errors.
pub async fn validate_rg_arm_policy_readonly(
    subscription_id: &str,
    rg_name: &str,
    region: &str,
    effective_tags: &BTreeMap<String, String>,
) -> Option<crate::hub_bootstrap_exec::FailureClassification> {
    let sub = subscription_id.trim();
    let rg = rg_name.trim();
    let loc = region.trim();
    if sub.is_empty() || rg.is_empty() || loc.is_empty() {
        return None;
    }

    let template = json!({
        "$schema": "https://schema.management.azure.com/schemas/2018-05-01/subscriptionDeploymentTemplate.json#",
        "contentVersion": "1.0.0.0",
        "resources": [
            {
                "type": "Microsoft.Resources/resourceGroups",
                "apiVersion": "2021-04-01",
                "name": rg,
                "location": loc,
                "tags": effective_tags
            }
        ]
    });
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = std::env::temp_dir().join(format!(
        "fdai-dryrun-rg-validate-{}-{nonce}.json",
        std::process::id()
    ));
    let Ok(body) = serde_json::to_vec(&template) else {
        return None;
    };
    if std::fs::write(&tmp_path, body).is_err() {
        return None;
    }

    let mut cmd = Command::new("az");
    cmd.args([
        "deployment",
        "sub",
        "validate",
        "--subscription",
        sub,
        "--location",
        loc,
        "--template-file",
    ])
    .arg(&tmp_path)
    .args(["-o", "json"])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    let output = tokio::time::timeout(
        Duration::from_secs(ARM_VALIDATE_TIMEOUT_SECS),
        cmd.output(),
    )
    .await;
    let _ = std::fs::remove_file(&tmp_path);

    let Ok(Ok(out)) = output else {
        return None;
    };
    if out.status.success() {
        return None;
    }
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lower = combined.to_ascii_lowercase();
    if lower.contains("requestdisallowedbypolicy")
        || lower.contains("disallowedbypolicy")
        || lower.contains("policyviolation")
    {
        let mut diag = crate::hub_bootstrap_exec::classify_bootstrap_failure(&combined);
        diag.retryable = true;
        return Some(diag);
    }
    None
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
    let raw_val = match run_policy_assignment_list(subscription_id, clean_rg).await {
        Ok(val) => val,
        Err(err) if clean_rg.is_some() && err != "policy_assignments_read_forbidden" => {
            match run_policy_assignment_list(subscription_id, None).await {
                Ok(val) => val,
                Err(sub_err) => return ReadOnlyPolicyInspection::not_measured(&sub_err),
            }
        }
        Err(err) => return ReadOnlyPolicyInspection::not_measured(&err),
    };
    let mut inspection = inspect_policy_assignments_from_json(&raw_val);
    let targets = collect_tag_policy_definition_targets(&raw_val);
    if !targets.is_empty() {
        let mut join_set = tokio::task::JoinSet::new();
        for (def_id, params) in targets {
            join_set.spawn(async move {
                let def_json = fetch_policy_definition_readonly(&def_id).await;
                (def_json, params)
            });
        }
        while let Some(res) = join_set.join_next().await {
            if let Ok((Some(def_json), params)) = res {
                merge_policy_definition_rule_into_inspection(
                    &mut inspection,
                    &def_json,
                    params.as_ref(),
                );
            }
        }
    }
    inspection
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

    #[test]
    fn merges_custom_policy_definition_rule_allowed_tag_values_and_evaluates_plan() {
        let assignments = json!([
            {
                "name": "9eb3494ab7a9459bb937e555",
                "displayName": "Tag 입력 필수 = \"env\", 값 입력 필수 = \"운영환경 Name\" to Resourcegroups",
                "enforcementMode": "Default",
                "scope": "/providers/Microsoft.Management/managementGroups/mg-customer",
                "policyDefinitionId": "/providers/Microsoft.Management/managementGroups/mg-customer/providers/Microsoft.Authorization/policyDefinitions/custom-env-tag",
                "parameters": {}
            }
        ]);
        let mut ins = inspect_policy_assignments_from_json(&assignments);
        assert_eq!(ins.required_tags, vec!["env"]);
        assert!(ins.allowed_tag_values.is_empty());

        // Custom policy definition rule matching the exact customer Management Group Deny policy.
        let custom_def = json!({
            "properties": {
                "policyRule": {
                    "if": {
                        "allOf": [
                            { "field": "type", "equals": "Microsoft.Resources/subscriptions/resourceGroups" },
                            {
                                "not": {
                                    "field": "tags['env']",
                                    "in": ["prd", "dev", "qas", "poc", "com"]
                                }
                            }
                        ]
                    },
                    "then": { "effect": "deny" }
                }
            }
        });
        merge_policy_definition_rule_into_inspection(&mut ins, &custom_def, None);
        assert_eq!(
            ins.allowed_tag_values.get("env").cloned().unwrap_or_default(),
            vec!["prd", "dev", "qas", "poc", "com"]
        );

        // Audit-only policy definition must be ignored as non-blocking.
        let audit_def = json!({
            "properties": {
                "policyRule": {
                    "if": { "field": "tags['costCenter']", "exists": "false" },
                    "then": { "effect": "audit" }
                }
            }
        });
        merge_policy_definition_rule_into_inspection(&mut ins, &audit_def, None);
        assert!(!ins.required_tags.iter().any(|k| k.eq_ignore_ascii_case("costCenter")));

        // Dry-run evaluation flags env=prod against policy allowing ["prd", "dev", "qas", "poc", "com"].
        let mut prod_tags = BTreeMap::new();
        prod_tags.insert(String::from("env"), String::from("prod"));
        prod_tags.insert(String::from("service"), String::from("fdai"));
        let conflict = evaluate_plan_against_policy(
            "koreacentral",
            "production",
            "console",
            "private-backends",
            &prod_tags,
            &ins,
        )
        .expect("env=prod should be flagged during dry-run");
        assert_eq!(conflict.category, "azure_policy_denied");
        assert!(conflict.retryable);
        assert_eq!(conflict.missing_tags, vec!["env"]);
        assert_eq!(
            conflict.allowed_tag_values.get("env").cloned().unwrap_or_default(),
            vec!["prd", "dev", "qas", "poc", "com"]
        );
        assert!(conflict.remediation.contains("'prod'"));

        // Switching to env=prd clears the dry-run conflict.
        let mut prd_tags = BTreeMap::new();
        prd_tags.insert(String::from("env"), String::from("prd"));
        prd_tags.insert(String::from("service"), String::from("fdai"));
        assert!(evaluate_plan_against_policy(
            "koreacentral",
            "production",
            "console",
            "private-backends",
            &prd_tags,
            &ins,
        )
        .is_none());

        // Allowed location & public network access conflicts are also detected in dry-run.
        ins.allowed_locations_restricted = true;
        ins.allowed_locations = vec![String::from("koreacentral"), String::from("koreasouth")];
        let loc_conflict = evaluate_plan_against_policy(
            "eastus",
            "production",
            "console",
            "private-backends",
            &prd_tags,
            &ins,
        )
        .expect("disallowed region should be flagged");
        assert_eq!(loc_conflict.allowed_locations, vec!["koreacentral", "koreasouth"]);

        ins.public_network_access_restricted = true;
        let net_conflict = evaluate_plan_against_policy(
            "koreacentral",
            "production",
            "console",
            "public",
            &prd_tags,
            &ins,
        )
        .expect("public network mode should be flagged when PNA policy active");
        assert_eq!(
            net_conflict.recommended_network_mode.as_deref(),
            Some("private-backends")
        );
    }
}
