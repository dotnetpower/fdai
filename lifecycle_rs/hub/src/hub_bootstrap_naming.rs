//! Customer-agnostic enterprise resource naming convention engine and
//! pre-creation Azure resource-name manifest builder for Lifecycle Hub `/setup`.
//!
//! Supports:
//! - Default Microsoft CAF naming (`mode = "caf"`), preserving existing defaults.
//! - Custom enterprise pattern (`mode = "custom"`):
//!   `[prefix?]-[org]-[system]-[type_code]-[role?]-[workload?]-[mgmt?]-[zone?]-[postfix?]`
//!   with automatic hyphen-stripping for ACR and Storage Account, customizable
//!   type codes, and per-resource manual overrides.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hub_bootstrap::BootstrapMatrixSelection;
use crate::hub_bootstrap_validation::{default_resource_group_name, validate_azure_resource_group};
use crate::hub_state::sha256_hex;

pub const KNOWN_RESOURCE_KEYS: &[&str] = &[
    "resource_group",
    "vnet",
    "subnet_aca",
    "subnet_pe",
    "subnet_aks",
    "acr",
    "storage_account",
    "postgres",
    "aks_cluster",
    "aca_env",
    "ca_console",
    "ca_operator",
    "ca_core",
    "ca_postgres",
    "uami_console",
    "uami_core",
    "pe_file",
];

pub const KNOWN_TYPE_CODE_KEYS: &[&str] = &[
    "rg", "vnet", "subnet", "acr", "storage", "postgres", "aks", "cae", "ca", "uami", "pe", "kv",
    "eh", "cdn",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamingConvention {
    #[serde(default = "default_naming_mode")]
    pub mode: String,
    #[serde(default)]
    pub org_code: String,
    #[serde(default)]
    pub system_code: String,
    #[serde(default)]
    pub workload_code: String,
    #[serde(default)]
    pub mgmt_code: String,
    #[serde(default)]
    pub zone_code: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub postfix: String,
    #[serde(default)]
    pub type_codes: BTreeMap<String, String>,
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
}

fn default_naming_mode() -> String {
    String::from("caf")
}

impl NamingConvention {
    #[must_use]
    pub fn is_custom_active(&self) -> bool {
        self.mode == "custom"
            || !self.org_code.is_empty()
            || !self.prefix.is_empty()
            || !self.postfix.is_empty()
            || !self.workload_code.is_empty()
            || !self.mgmt_code.is_empty()
            || !self.zone_code.is_empty()
            || !self.type_codes.is_empty()
            || !self.overrides.is_empty()
    }

    #[must_use]
    pub fn type_code<'a>(&'a self, kind: &'a str) -> &'a str {
        if let Some(custom) = self.type_codes.get(kind).map(String::as_str) {
            if !custom.is_empty() {
                return custom;
            }
        }
        match kind {
            "rg" => "rg",
            "vnet" => "vnet",
            "subnet" => "sbn",
            "acr" => "acr",
            "storage" => "st",
            "postgres" => "pgdb",
            "aks" => "aks",
            "cae" => "cae",
            "ca" => "ca",
            "uami" => "id",
            "pe" => "pep",
            "kv" => "kv",
            "eh" => "eh",
            "cdn" => "cdn",
            _ => kind,
        }
    }

    #[must_use]
    pub fn digest_fragment(&self) -> String {
        let mut out = format!(
            "{}:{}:{}:{}:{}:{}:{}:{}",
            self.mode,
            self.org_code,
            self.system_code,
            self.workload_code,
            self.mgmt_code,
            self.zone_code,
            self.prefix,
            self.postfix
        );
        for (k, v) in &self.type_codes {
            out.push_str(&format!(";tc:{k}={v}"));
        }
        for (k, v) in &self.overrides {
            out.push_str(&format!(";ov:{k}={v}"));
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedResourceName {
    pub key: String,
    pub resource_type: String,
    pub label: String,
    pub label_ko: String,
    pub name: String,
    pub source: String,
    pub valid: bool,
    pub error: Option<String>,
}

fn validate_token(raw: &str, max_len: usize, allow_hyphen: bool) -> Result<String, &'static str> {
    let t = raw.trim().to_ascii_lowercase();
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.len() > max_len || t.starts_with('-') || t.ends_with('-') || t.contains("--") {
        return Err("invalid_naming_token");
    }
    let ok = t.bytes().all(|b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || (allow_hyphen && b == b'-')
    });
    if ok {
        Ok(t)
    } else {
        Err("invalid_naming_token")
    }
}

pub fn parse_and_validate_naming_convention(raw: &Value) -> Result<NamingConvention, &'static str> {
    let Some(obj) = raw.as_object() else {
        return Err("invalid_naming_convention");
    };
    let mode_raw = obj
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("caf")
        .trim()
        .to_ascii_lowercase();
    let mode = match mode_raw.as_str() {
        "" | "caf" => String::from("caf"),
        "custom" => String::from("custom"),
        _ => return Err("invalid_naming_mode"),
    };
    let org_code = validate_token(
        obj.get("org_code").and_then(Value::as_str).unwrap_or(""),
        12,
        false,
    )?;
    let system_code = validate_token(
        obj.get("system_code").and_then(Value::as_str).unwrap_or(""),
        12,
        false,
    )?;
    let workload_code = validate_token(
        obj.get("workload_code")
            .and_then(Value::as_str)
            .unwrap_or(""),
        12,
        false,
    )?;
    let mgmt_code = validate_token(
        obj.get("mgmt_code").and_then(Value::as_str).unwrap_or(""),
        12,
        false,
    )?;
    let zone_code = validate_token(
        obj.get("zone_code").and_then(Value::as_str).unwrap_or(""),
        8,
        false,
    )?;
    let prefix = validate_token(
        obj.get("prefix").and_then(Value::as_str).unwrap_or(""),
        16,
        true,
    )?;
    let postfix = validate_token(
        obj.get("postfix").and_then(Value::as_str).unwrap_or(""),
        16,
        true,
    )?;

    let mut type_codes = BTreeMap::new();
    if let Some(tc_obj) = obj.get("type_codes").and_then(Value::as_object) {
        for (k, v) in tc_obj {
            if !KNOWN_TYPE_CODE_KEYS.contains(&k.as_str()) {
                return Err("unknown_naming_type_code");
            }
            let Some(val_str) = v.as_str() else {
                return Err("invalid_naming_token");
            };
            let clean = validate_token(val_str, 10, false)?;
            if !clean.is_empty() {
                type_codes.insert(k.clone(), clean);
            }
        }
    }

    let mut overrides = BTreeMap::new();
    if let Some(ov_obj) = obj.get("overrides").and_then(Value::as_object) {
        for (k, v) in ov_obj {
            if !KNOWN_RESOURCE_KEYS.contains(&k.as_str()) {
                return Err("unknown_resource_override_key");
            }
            let Some(val_str) = v.as_str() else {
                return Err("invalid_resource_name_override");
            };
            let trimmed = val_str.trim();
            if !trimmed.is_empty() {
                validate_arm_name_for_key(k, trimmed)?;
                overrides.insert(k.clone(), trimmed.to_string());
            }
        }
    }

    Ok(NamingConvention {
        mode,
        org_code,
        system_code,
        workload_code,
        mgmt_code,
        zone_code,
        prefix,
        postfix,
        type_codes,
        overrides,
    })
}

/// Validate a resource name against Azure ARM charset and length limits for `key`.
pub fn validate_arm_name_for_key(key: &str, raw: &str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("empty_resource_name");
    }
    let ok = match key {
        "resource_group" => validate_azure_resource_group(t).is_ok(),
        "acr" => {
            (5..=50).contains(&t.len())
                && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
        "storage_account" => {
            (3..=24).contains(&t.len())
                && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
        "aca_env" | "ca_console" | "ca_operator" | "ca_core" | "ca_postgres" => {
            (2..=32).contains(&t.len())
                && t.as_bytes()[0].is_ascii_lowercase()
                && (t.as_bytes()[t.len() - 1].is_ascii_lowercase()
                    || t.as_bytes()[t.len() - 1].is_ascii_digit())
                && !t.contains("--")
                && t.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        }
        "postgres" => {
            (3..=63).contains(&t.len())
                && (t.as_bytes()[0].is_ascii_lowercase() || t.as_bytes()[0].is_ascii_digit())
                && (t.as_bytes()[t.len() - 1].is_ascii_lowercase()
                    || t.as_bytes()[t.len() - 1].is_ascii_digit())
                && t.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        }
        "aks_cluster" => {
            (1..=63).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }
        "vnet" | "pe_file" => {
            let min_len = if key == "pe_file" { 2 } else { 1 };
            (min_len..=64).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }
        "subnet_aca" | "subnet_pe" | "subnet_aks" => {
            (1..=80).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }
        "uami_console" | "uami_core" => {
            (3..=128).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }
        _ => return Err("unknown_resource_override_key"),
    };
    if ok {
        Ok(t.to_string())
    } else {
        Err("invalid_azure_resource_name")
    }
}

fn region_short_token(region: &str) -> String {
    match region.trim().to_ascii_lowercase().as_str() {
        "koreacentral" => String::from("krc"),
        "koreasouth" => String::from("krs"),
        "westus3" => String::from("wus3"),
        "westus2" => String::from("wus2"),
        "eastus" => String::from("eus"),
        "eastus2" => String::from("eus2"),
        "japaneast" => String::from("jpe"),
        "japanwest" => String::from("jpw"),
        "southeastasia" => String::from("sea"),
        "eastasia" => String::from("ea"),
        "westeurope" => String::from("weu"),
        "northeurope" => String::from("neu"),
        other => other.chars().take(6).collect(),
    }
}

fn compose_hyphenated(parts: &[&str], max_len: usize) -> String {
    let mut joined = parts
        .iter()
        .map(|s| s.trim().trim_matches('-'))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    while joined.contains("--") {
        joined = joined.replace("--", "-");
    }
    if joined.len() > max_len {
        joined.truncate(max_len);
        while joined.ends_with('-') {
            joined.pop();
        }
    }
    joined
}

fn compose_alnum(parts: &[&str], max_len: usize) -> String {
    let mut s: String = parts
        .iter()
        .flat_map(|p| p.chars())
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if s.len() > max_len {
        s.truncate(max_len);
    }
    s
}

/// Resolve the complete list of Azure resources and their exact names before creation.
#[must_use]
pub fn resolve_planned_resources(
    sel: &BootstrapMatrixSelection,
    subscription_id: Option<&str>,
    explicit_rg: Option<&str>,
    explicit_vnet_name: Option<&str>,
    explicit_vnet_cidr: Option<&str>,
    naming: &NamingConvention,
) -> Vec<PlannedResourceName> {
    let rt_slug = if sel.runtime_platform == "container-apps" {
        "aca"
    } else {
        "aks"
    };
    let region_short = region_short_token(&sel.region);
    let sub_hash = subscription_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|id| sha256_hex(id.as_bytes())[..6].to_string())
        .unwrap_or_default();

    let custom_pattern = naming.mode == "custom"
        || !naming.org_code.is_empty()
        || !naming.prefix.is_empty()
        || !naming.postfix.is_empty()
        || !naming.workload_code.is_empty()
        || !naming.mgmt_code.is_empty()
        || !naming.zone_code.is_empty()
        || !naming.type_codes.is_empty();

    let sys = if naming.system_code.is_empty() {
        "fdai"
    } else {
        naming.system_code.as_str()
    };

    let build_pattern = |type_kind: &str, role: &str, default_zone: &str, max_len: usize| -> String {
        let tc = naming.type_code(type_kind);
        let zone = if !naming.zone_code.is_empty() {
            naming.zone_code.as_str()
        } else {
            default_zone
        };
        compose_hyphenated(
            &[
                naming.prefix.as_str(),
                naming.org_code.as_str(),
                sys,
                tc,
                role,
                naming.workload_code.as_str(),
                naming.mgmt_code.as_str(),
                zone,
                naming.postfix.as_str(),
            ],
            max_len,
        )
    };

    let build_alnum_pattern = |type_kind: &str, max_len: usize| -> String {
        let tc = naming.type_code(type_kind);
        compose_alnum(
            &[
                naming.prefix.as_str(),
                naming.org_code.as_str(),
                sys,
                naming.workload_code.as_str(),
                tc,
                naming.mgmt_code.as_str(),
                naming.postfix.as_str(),
            ],
            max_len,
        )
    };

    let make_row = |key: &str,
                    resource_type: &str,
                    label: &str,
                    label_ko: &str,
                    caf_name: String,
                    pattern_name: String,
                    extra_override: Option<&str>|
     -> PlannedResourceName {
        let (name, source) = if let Some(ov) = extra_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| naming.overrides.get(key).map(String::as_str))
        {
            (ov.to_string(), String::from("override"))
        } else if custom_pattern {
            (pattern_name, String::from("pattern"))
        } else {
            (caf_name, String::from("caf"))
        };
        let (valid, error) = match validate_arm_name_for_key(key, &name) {
            Ok(_) => (true, None),
            Err(code) => (false, Some(code.to_string())),
        };
        PlannedResourceName {
            key: key.to_string(),
            resource_type: resource_type.to_string(),
            label: label.to_string(),
            label_ko: label_ko.to_string(),
            name,
            source,
            valid,
            error,
        }
    };

    let mut rows = Vec::with_capacity(14);
    let caf_rg = default_resource_group_name(&sel.runtime_platform, &sel.region, subscription_id);
    rows.push(make_row(
        "resource_group",
        "Microsoft.Resources/resourceGroups",
        "Resource group",
        "리소스 그룹",
        caf_rg,
        build_pattern("rg", "", "", 90),
        explicit_rg,
    ));

    let is_aca = sel.runtime_platform == "container-apps";
    let is_self_hosted_pg = sel.database_placement != "postgres-flex";
    let has_vnet = !is_aca
        || is_self_hosted_pg
        || explicit_vnet_name.map_or(false, |s| !s.trim().is_empty())
        || explicit_vnet_cidr.map_or(false, |s| !s.trim().is_empty())
        || naming.overrides.contains_key("vnet");

    let caf_acr = if sub_hash.is_empty() {
        String::from("crfdaiconsole")
    } else {
        format!("crfdaiconsole{sub_hash}")
    };
    rows.push(make_row(
        "acr",
        "Microsoft.ContainerRegistry/registries",
        "Container Registry (ACR)",
        "컨테이너 레지스트리 (ACR)",
        caf_acr,
        build_alnum_pattern("acr", 50),
        None,
    ));

    if has_vnet {
        rows.push(make_row(
            "vnet",
            "Microsoft.Network/virtualNetworks",
            "Virtual Network (VNet)",
            "가상 네트워크 (VNet)",
            format!("vnet-fdai-{rt_slug}-{region_short}"),
            build_pattern("vnet", "", "", 64),
            explicit_vnet_name,
        ));
        if is_aca {
            rows.push(make_row(
                "subnet_aca",
                "Microsoft.Network/virtualNetworks/subnets",
                "ACA infrastructure subnet",
                "ACA 인프라 서브넷",
                String::from("snet-fdai-aca"),
                build_pattern("subnet", "app", "pri", 80),
                None,
            ));
            if is_self_hosted_pg {
                rows.push(make_row(
                    "subnet_pe",
                    "Microsoft.Network/virtualNetworks/subnets",
                    "Private Endpoint subnet",
                    "Private Endpoint 서브넷",
                    String::from("snet-fdai-pe"),
                    build_pattern("subnet", "db", "pri", 80),
                    None,
                ));
            }
        } else {
            rows.push(make_row(
                "subnet_aks",
                "Microsoft.Network/virtualNetworks/subnets",
                "AKS node subnet",
                "AKS 노드 서브넷",
                String::from("snet-fdai-aks"),
                build_pattern("subnet", "aks", "pri", 80),
                None,
            ));
        }
    }

    if is_aca {
        rows.push(make_row(
            "aca_env",
            "Microsoft.App/managedEnvironments",
            "Container Apps Environment",
            "Container Apps 환경",
            format!("cae-fdai-console-{region_short}"),
            build_pattern("cae", "", "", 32),
            None,
        ));
        rows.push(make_row(
            "ca_console",
            "Microsoft.App/containerApps",
            "Console web app",
            "콘솔 웹 앱",
            String::from("ca-fdai-console-v4"),
            build_pattern("ca", "web", "", 32),
            None,
        ));
        rows.push(make_row(
            "ca_operator",
            "Microsoft.App/containerApps",
            "Operator service app",
            "오퍼레이터 서비스 앱",
            String::from("ca-fdai-operator"),
            build_pattern("ca", "ops", "", 32),
            None,
        ));
        rows.push(make_row(
            "ca_core",
            "Microsoft.App/containerApps",
            "Core control-plane app",
            "코어 컨트롤플레인 앱",
            String::from("ca-fdai-core"),
            build_pattern("ca", "core", "", 32),
            None,
        ));
        if is_self_hosted_pg {
            rows.push(make_row(
                "ca_postgres",
                "Microsoft.App/containerApps",
                "Self-hosted PostgreSQL app",
                "자체 호스팅 PostgreSQL 앱",
                String::from("ca-fdai-postgres"),
                build_pattern("ca", "pg", "", 32),
                None,
            ));
            let caf_sa = if sub_hash.is_empty() {
                String::from("stfdaipgnfs")
            } else {
                format!("stfdaipgnfs{sub_hash}")
            };
            let sa_row = make_row(
                "storage_account",
                "Microsoft.Storage/storageAccounts",
                "NFS Storage Account",
                "NFS 스토리지 계정",
                caf_sa,
                build_alnum_pattern("storage", 24),
                None,
            );
            let caf_pe = format!("pep-{}-file", sa_row.name);
            rows.push(sa_row);
            rows.push(make_row(
                "pe_file",
                "Microsoft.Network/privateEndpoints",
                "Storage Private Endpoint",
                "스토리지 Private Endpoint",
                caf_pe,
                build_pattern("pe", "file", "", 64),
                None,
            ));
        }
    } else {
        let caf_aks = if sub_hash.is_empty() {
            format!("aks-fdai-console-{region_short}")
        } else {
            format!("aks-fdai-console-{region_short}-{sub_hash}")
        };
        rows.push(make_row(
            "aks_cluster",
            "Microsoft.ContainerService/managedClusters",
            "AKS cluster",
            "AKS 클러스터",
            caf_aks,
            build_pattern("aks", "", "", 63),
            None,
        ));
    }

    if !is_self_hosted_pg {
        let caf_pg = if sub_hash.is_empty() {
            format!("psql-fdai-console-{region_short}")
        } else {
            format!("psql-fdai-console-{region_short}-{sub_hash}")
        };
        rows.push(make_row(
            "postgres",
            "Microsoft.DBforPostgreSQL/flexibleServers",
            "PostgreSQL Flexible Server",
            "PostgreSQL Flexible Server",
            caf_pg,
            build_pattern("postgres", "", "", 63),
            None,
        ));
    }

    rows.push(make_row(
        "uami_console",
        "Microsoft.ManagedIdentity/userAssignedIdentities",
        "Console Managed Identity",
        "콘솔 관리 ID",
        format!("id-fdai-console-{region_short}"),
        build_pattern("uami", "console", "", 128),
        None,
    ));
    rows.push(make_row(
        "uami_core",
        "Microsoft.ManagedIdentity/userAssignedIdentities",
        "Core Observer Managed Identity",
        "코어 관찰자 관리 ID",
        format!("id-fdai-core-observer-{region_short}"),
        build_pattern("uami", "core", "", 128),
        None,
    ));

    // Reject duplicate names among sibling resources of the same Azure resource type
    // (e.g. duplicate Container App names, duplicate subnet names, or duplicate UAMIs).
    let mut seen_by_type: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    for row in &mut rows {
        let lower = row.name.to_ascii_lowercase();
        let entry = seen_by_type.entry(row.resource_type.clone()).or_default();
        if !entry.insert(lower) {
            row.valid = false;
            row.error = Some(String::from("duplicate_resource_name"));
        }
    }

    rows
}

#[must_use]
pub fn format_equivalent_cli_naming_suffix(naming: &NamingConvention) -> String {
    if !naming.is_custom_active() {
        return String::new();
    }
    let mut out = String::from(" --allow-custom-naming");
    if !naming.org_code.is_empty() {
        out.push_str(&format!(" --naming-org {}", naming.org_code));
    }
    if !naming.system_code.is_empty() {
        out.push_str(&format!(" --naming-system {}", naming.system_code));
    }
    if !naming.workload_code.is_empty() {
        out.push_str(&format!(" --naming-workload {}", naming.workload_code));
    }
    if !naming.mgmt_code.is_empty() {
        out.push_str(&format!(" --naming-mgmt {}", naming.mgmt_code));
    }
    if !naming.zone_code.is_empty() {
        out.push_str(&format!(" --naming-zone {}", naming.zone_code));
    }
    if !naming.prefix.is_empty() {
        out.push_str(&format!(" --naming-prefix {}", naming.prefix));
    }
    if !naming.postfix.is_empty() {
        out.push_str(&format!(" --naming-postfix {}", naming.postfix));
    }
    out
}

#[must_use]
pub fn planned_resources_to_json(rows: &[PlannedResourceName]) -> Value {
    json!(rows)
}

#[must_use]
pub fn planned_resources_digest_input(rows: &[PlannedResourceName]) -> String {
    rows.iter()
        .map(|r| format!("{}={}", r.key, r.name))
        .collect::<Vec<_>>()
        .join(",")
}

/// Convert custom planned resources into strict shell-free CLI flags for `deploy-console-azure.sh`.
pub fn append_naming_cli_args(
    argv: &mut Vec<String>,
    naming: &NamingConvention,
    planned: &[PlannedResourceName],
) -> Result<(), &'static str> {
    if !naming.is_custom_active() {
        return Ok(());
    }
    argv.push(String::from("--allow-custom-naming"));
    if !naming.org_code.is_empty() {
        argv.push(String::from("--naming-org"));
        argv.push(naming.org_code.clone());
    }
    if !naming.system_code.is_empty() {
        argv.push(String::from("--naming-system"));
        argv.push(naming.system_code.clone());
    }
    if !naming.workload_code.is_empty() {
        argv.push(String::from("--naming-workload"));
        argv.push(naming.workload_code.clone());
    }
    if !naming.mgmt_code.is_empty() {
        argv.push(String::from("--naming-mgmt"));
        argv.push(naming.mgmt_code.clone());
    }
    if !naming.zone_code.is_empty() {
        argv.push(String::from("--naming-zone"));
        argv.push(naming.zone_code.clone());
    }
    if !naming.prefix.is_empty() {
        argv.push(String::from("--naming-prefix"));
        argv.push(naming.prefix.clone());
    }
    if !naming.postfix.is_empty() {
        argv.push(String::from("--naming-postfix"));
        argv.push(naming.postfix.clone());
    }
    for row in planned {
        if !row.valid {
            return Err("invalid_azure_resource_name");
        }
        let flag = match row.key.as_str() {
            // resource_group and vnet are forwarded separately by BootstrapExecTarget
            "resource_group" | "vnet" => continue,
            "acr" => "--acr-name",
            "storage_account" => "--storage-account",
            "aks_cluster" => "--aks-cluster",
            "aca_env" => "--env-name",
            "subnet_aca" => "--subnet-aca-name",
            "subnet_pe" => "--subnet-pe-name",
            "subnet_aks" => "--subnet-aks-name",
            "postgres" => "--pg-server-name",
            "uami_console" => "--uami-console-name",
            "uami_core" => "--uami-core-name",
            "ca_console" => "--ca-console-name",
            "ca_operator" => "--ca-operator-name",
            "ca_core" => "--ca-core-name",
            "ca_postgres" => "--ca-postgres-name",
            "pe_file" => "--pe-file-name",
            _ => continue,
        };
        argv.push(String::from(flag));
        argv.push(row.name.clone());
    }
    Ok(())
}
