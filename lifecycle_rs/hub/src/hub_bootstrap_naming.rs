// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Customer-agnostic enterprise resource naming convention engine and
//! pre-creation Azure resource-name manifest builder for Lifecycle Hub `/setup`.
//!
//! Supports 3-tier naming resolution for every Azure resource provisioned by
//! `deploy-console-azure.sh` (ACA, AKS, Container Apps, Jobs, Log Analytics,
//! Subnets, VNet, ACR, Storage, Private Endpoints, UAMIs, Entra App, Managed PG):
//! 1. Default Microsoft CAF naming (`mode = "caf"`), preserving existing defaults.
//! 2. Flexible enterprise templates (`mode = "custom"`):
//!    - Organization / system / env / workload / mgmt / zone / prefix / postfix variables
//!    - Category & per-resource template patterns with `{org}`, `{system}`,
//!      `{system_short}`, `{env}`, `{region}`, `{type}`, `{role}`, `{workload}`,
//!      `{mgmt}`, `{zone}`, `{index}`, `{uniq}`, `{prefix}`, `{postfix}` tokens
//!    - Customizable resource type codes (`vnet`, `sbn`, `kv`, `acr`, `pgdb`, `eh`, `cdn`, ...)
//!    - Automatic alphanumeric normalization for hyphen-free Azure resources (ACR, Storage, NodePool)
//! 3. Per-resource manual overrides (`overrides`) with strict ARM validation and duplicate detection.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hub_bootstrap::BootstrapMatrixSelection;
use crate::hub_bootstrap_validation::{default_resource_group_name, validate_azure_resource_group};
use crate::hub_state::sha256_hex;

/// Every Azure resource created by Lifecycle Hub `/setup` (`deploy-console-azure.sh`)
/// plus extension ARM validation keys for enterprise profiles.
pub const KNOWN_RESOURCE_KEYS: &[&str] = &[
    "resource_group",
    "acr",
    "uami_console",
    "uami_operator",
    "uami_core",
    "uami_agent",
    "entra_app",
    "vnet",
    "subnet_aca",
    "subnet_pe",
    "subnet_aks",
    "subnet_probe",
    "log_analytics",
    "app_insights",
    "aca_env",
    "ca_console",
    "ca_operator",
    "ca_core",
    "ca_postgres",
    "caj_pg_migrate",
    "storage_account",
    "storage_share",
    "pe_file",
    "pe_file_psc",
    "private_dns_link",
    "pe_acr",
    "pe_acr_psc",
    "dns_link_acr",
    "key_vault",
    "pe_key_vault",
    "pe_key_vault_psc",
    "dns_link_key_vault",
    "ai_account",
    "pe_ai",
    "pe_postgres",
    "pe_postgres_psc",
    "dns_link_postgres",
    "aks_cluster",
    "aks_node_rg",
    "aks_nodepool",
    "postgres",
    // Extension ARM validation keys (for Terraform / enterprise profiles)
    "eventhub_namespace",
    "frontdoor_profile",
    "vm",
];

pub const KNOWN_TYPE_CODE_KEYS: &[&str] = &[
    "rg", "vnet", "subnet", "acr", "storage", "share", "postgres", "aks", "aksnode", "cae", "ca",
    "caj", "uami", "pe", "psc", "dnslink", "law", "appi", "entra", "kv", "oai", "eh", "cdn", "vm",
];

pub const KNOWN_TEMPLATE_CATEGORIES: &[&str] = &[
    "default",
    "subnet",
    "container_app",
    "alphanumeric",
    "compute",
];

pub const KNOWN_TEMPLATE_TOKENS: &[&str] = &[
    "prefix",
    "org",
    "system",
    "system_short",
    "env",
    "region",
    "type",
    "role",
    "workload",
    "mgmt",
    "zone",
    "index",
    "uniq",
    "postfix",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamingConvention {
    #[serde(default = "default_naming_mode")]
    pub mode: String,
    #[serde(default)]
    pub org_code: String,
    #[serde(default)]
    pub system_code: String,
    #[serde(default)]
    pub system_short: String,
    #[serde(default)]
    pub env_code: String,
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
    #[serde(default = "default_delimiter")]
    pub delimiter: String,
    #[serde(default)]
    pub templates: BTreeMap<String, String>,
    #[serde(default)]
    pub type_codes: BTreeMap<String, String>,
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
}

impl Default for NamingConvention {
    fn default() -> Self {
        Self {
            mode: default_naming_mode(),
            org_code: String::new(),
            system_code: String::new(),
            system_short: String::new(),
            env_code: String::new(),
            workload_code: String::new(),
            mgmt_code: String::new(),
            zone_code: String::new(),
            prefix: String::new(),
            postfix: String::new(),
            delimiter: default_delimiter(),
            templates: BTreeMap::new(),
            type_codes: BTreeMap::new(),
            overrides: BTreeMap::new(),
        }
    }
}

fn default_naming_mode() -> String {
    String::from("caf")
}

fn default_delimiter() -> String {
    String::from("-")
}

impl NamingConvention {
    #[must_use]
    pub fn is_custom_active(&self) -> bool {
        self.mode == "custom"
            || !self.org_code.is_empty()
            || !self.system_code.is_empty()
            || !self.system_short.is_empty()
            || !self.env_code.is_empty()
            || !self.prefix.is_empty()
            || !self.postfix.is_empty()
            || !self.workload_code.is_empty()
            || !self.mgmt_code.is_empty()
            || !self.zone_code.is_empty()
            || self.delimiter != "-"
            || !self.templates.is_empty()
            || !self.type_codes.is_empty()
            || !self.overrides.is_empty()
    }

    #[must_use]
    pub fn has_pattern_inputs(&self) -> bool {
        self.mode == "custom"
            || !self.org_code.is_empty()
            || !self.system_code.is_empty()
            || !self.system_short.is_empty()
            || !self.env_code.is_empty()
            || !self.prefix.is_empty()
            || !self.postfix.is_empty()
            || !self.workload_code.is_empty()
            || !self.mgmt_code.is_empty()
            || !self.zone_code.is_empty()
            || self.delimiter != "-"
            || !self.templates.is_empty()
            || !self.type_codes.is_empty()
    }

    #[must_use]
    pub fn effective_delimiter(&self) -> &str {
        match self.delimiter.as_str() {
            "_" => "_",
            "" => "",
            _ => "-",
        }
    }

    #[must_use]
    pub fn type_code<'a>(&'a self, kind: &'a str) -> &'a str {
        if let Some(custom) = self.type_codes.get(kind).map(String::as_str) {
            if !custom.is_empty() {
                return custom;
            }
        }
        match kind {
            "rg" | "aksnode" => "rg",
            "vnet" => "vnet",
            "subnet" => "snet",
            "acr" => "cr",
            "storage" => "st",
            "share" => "share",
            "postgres" => "psql",
            "aks" => "aks",
            "cae" => "cae",
            "ca" => "ca",
            "caj" => "caj",
            "uami" => "id",
            "pe" => "pep",
            "psc" => "psc",
            "dnslink" => "link",
            "law" => "log",
            "appi" => "appi",
            "entra" => "app",
            "kv" => "kv",
            "oai" => "oai",
            "eh" => "evhns",
            "cdn" => "cdn",
            "vm" => "vm",
            _ => kind,
        }
    }

    #[must_use]
    pub fn digest_fragment(&self) -> String {
        let mut out = format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.mode,
            self.org_code,
            self.system_code,
            self.system_short,
            self.env_code,
            self.workload_code,
            self.mgmt_code,
            self.zone_code,
            self.prefix,
            self.postfix,
            self.delimiter
        );
        for (k, v) in &self.templates {
            out.push_str(&format!(";tpl:{k}={v}"));
        }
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
    pub category: String,
    pub resource_type: String,
    pub label: String,
    pub label_ko: String,
    pub name: String,
    pub source: String,
    pub max_len: usize,
    pub global_unique: bool,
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

fn validate_template_string(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 160 {
        return Err("invalid_naming_template");
    }
    let mut chars = trimmed.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut token = String::new();
            let mut closed = false;
            for tc in chars.by_ref() {
                if tc == '}' {
                    closed = true;
                    break;
                }
                if !tc.is_ascii_lowercase() && tc != '_' {
                    return Err("invalid_naming_template");
                }
                token.push(tc);
            }
            if !closed || !KNOWN_TEMPLATE_TOKENS.contains(&token.as_str()) {
                return Err("unknown_naming_template_token");
            }
        } else if c == '}'
            || (!c.is_ascii_lowercase() && !c.is_ascii_digit() && !matches!(c, '-' | '_' | '.'))
        {
            return Err("invalid_naming_template");
        }
    }
    Ok(trimmed.to_string())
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
    let system_short = validate_token(
        obj.get("system_short").and_then(Value::as_str).unwrap_or(""),
        8,
        false,
    )?;
    let env_code = validate_token(
        obj.get("env_code").and_then(Value::as_str).unwrap_or(""),
        8,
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
    let delimiter_raw = obj
        .get("delimiter")
        .and_then(Value::as_str)
        .unwrap_or("-");
    let delimiter = match delimiter_raw {
        "-" | "_" | "" => delimiter_raw.to_string(),
        _ => return Err("invalid_naming_delimiter"),
    };

    let mut templates = BTreeMap::new();
    if let Some(tpl_obj) = obj.get("templates").and_then(Value::as_object) {
        for (k, v) in tpl_obj {
            let key_ok = KNOWN_TEMPLATE_CATEGORIES.contains(&k.as_str())
                || KNOWN_RESOURCE_KEYS.contains(&k.as_str())
                || KNOWN_TYPE_CODE_KEYS.contains(&k.as_str());
            if !key_ok {
                return Err("unknown_naming_template_key");
            }
            let Some(val_str) = v.as_str() else {
                return Err("invalid_naming_template");
            };
            let clean = validate_template_string(val_str)?;
            if !clean.is_empty() {
                templates.insert(k.clone(), clean);
            }
        }
    }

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
        system_short,
        env_code,
        workload_code,
        mgmt_code,
        zone_code,
        prefix,
        postfix,
        delimiter,
        templates,
        type_codes,
        overrides,
    })
}

/// Return the Azure ARM maximum character length for `key`.
#[must_use]
pub fn max_len_for_key(key: &str) -> usize {
    match key {
        "aks_nodepool" => 12,
        "storage_account" | "key_vault" => 24,
        "ai_account" => 56,
        "aca_env" | "ca_console" | "ca_operator" | "ca_core" | "ca_postgres"
        | "caj_pg_migrate" => 32,
        "acr" | "eventhub_namespace" => 50,
        "postgres" | "aks_cluster" | "log_analytics" | "storage_share" => 63,
        "vnet" | "pe_file" | "pe_acr" | "pe_key_vault" | "pe_ai" | "pe_postgres" | "vm" => 64,
        "subnet_aca" | "subnet_pe" | "subnet_aks" | "subnet_probe" | "pe_file_psc" | "pe_acr_psc"
        | "pe_key_vault_psc" | "pe_postgres_psc" | "private_dns_link" | "dns_link_acr"
        | "dns_link_key_vault" | "dns_link_postgres" => 80,
        "resource_group" | "aks_node_rg" => 90,
        "entra_app" => 120,
        "uami_console" | "uami_operator" | "uami_core" | "uami_agent" => 128,
        "app_insights" | "frontdoor_profile" => 260,
        _ => 64,
    }
}

/// Whether `key` requires a globally unique Azure DNS name. The installer adds a hash to the DNS name of
/// the Azure OpenAI account, so its name only has to be unique in the resource group.
#[must_use]
pub fn is_global_unique_key(key: &str) -> bool {
    matches!(
        key,
        "acr" | "storage_account" | "postgres" | "key_vault" | "eventhub_namespace" | "frontdoor_profile"
    )
}

/// Validate a resource name against Azure ARM charset and length limits for `key`.
pub fn validate_arm_name_for_key(key: &str, raw: &str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("empty_resource_name");
    }
    let max_len = max_len_for_key(key);
    if t.len() > max_len {
        return Err("exceeds_max_length");
    }
    let ok = match key {
        "resource_group" | "aks_node_rg" => validate_azure_resource_group(t).is_ok(),
        "acr" => {
            (5..=50).contains(&t.len())
                && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
        "storage_account" => {
            (3..=24).contains(&t.len())
                && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
        "storage_share" => {
            (3..=63).contains(&t.len())
                && (t.as_bytes()[0].is_ascii_lowercase() || t.as_bytes()[0].is_ascii_digit())
                && (t.as_bytes()[t.len() - 1].is_ascii_lowercase()
                    || t.as_bytes()[t.len() - 1].is_ascii_digit())
                && !t.contains("--")
                && t.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        }
        "aca_env" | "ca_console" | "ca_operator" | "ca_core" | "ca_postgres"
        | "caj_pg_migrate" => {
            (2..=32).contains(&t.len())
                && t.as_bytes()[0].is_ascii_lowercase()
                && (t.as_bytes()[t.len() - 1].is_ascii_lowercase()
                    || t.as_bytes()[t.len() - 1].is_ascii_digit())
                && !t.contains("--")
                && t.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        }
        "log_analytics" => {
            (4..=63).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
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
        "aks_nodepool" => {
            (1..=12).contains(&t.len())
                && t.as_bytes()[0].is_ascii_lowercase()
                && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
        // The name also starts a public DNS name.
        "ai_account" => {
            let edge = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
            (3..=56).contains(&t.len())
                && edge(t.as_bytes()[0])
                && edge(t.as_bytes()[t.len() - 1])
                && t.bytes().all(|b| edge(b) || b == b'-')
        }
        "vnet" | "pe_file" | "pe_acr" | "pe_key_vault" | "pe_ai" | "pe_postgres" => {
            let min_len = if key == "vnet" { 1 } else { 2 };
            (min_len..=64).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }
        "subnet_aca" | "subnet_pe" | "subnet_aks" | "subnet_probe" | "pe_file_psc" | "pe_acr_psc"
        | "pe_key_vault_psc" | "pe_postgres_psc" | "private_dns_link" | "dns_link_acr"
        | "dns_link_key_vault" | "dns_link_postgres" => {
            (1..=80).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }
        "uami_console" | "uami_operator" | "uami_core" | "uami_agent" => {
            (3..=128).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }
        "app_insights" => {
            (1..=260).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }
        "entra_app" => {
            (1..=120).contains(&t.len())
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b' '))
        }
        "key_vault" => {
            (3..=24).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphabetic()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && !t.contains("--")
                && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }
        "eventhub_namespace" => {
            (6..=50).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphabetic()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }
        "frontdoor_profile" => {
            (1..=260).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }
        "vm" => {
            (1..=64).contains(&t.len())
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
                && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }
        _ => return Err("unknown_resource_override_key"),
    };
    if ok {
        Ok(t.to_string())
    } else {
        Err("invalid_azure_resource_name")
    }
}

/// Resolves a reviewed Azure public-region slug to its canonical Microsoft CAF short token
/// using the single source of truth in `fdai-contracts::azure_naming` (fail-closed, no truncation).
pub fn try_region_short_token(region: &str) -> Result<&'static str, &'static str> {
    fdai_contracts::azure_naming::azure_region_short_name(region)
        .map_err(|_| "invalid_azure_region")
}

/// Resolves a reviewed Azure public-region slug to its canonical Microsoft CAF short token.
/// Unknown regions never truncate; they return an empty string (callers validate via
/// `is_valid_azure_region` before reaching naming resolution).
#[must_use]
pub fn region_short_token(region: &str) -> String {
    try_region_short_token(region)
        .map(String::from)
        .unwrap_or_default()
}

/// Applies FDAI length-safety rules per `deployment-resource-conventions.md`:
/// if `candidate` exceeds `max_len`, first substitute `fdai` with the documented
/// short token `aip`, and if it still exceeds `max_len`, append a deterministic
/// 6-hex SHA-256 suffix within `max_len` rather than colliding via raw truncation.
#[must_use]
pub fn enforce_length_safety(candidate: &str, max_len: usize, allow_hyphen: bool) -> String {
    if candidate.len() <= max_len {
        return candidate.to_string();
    }
    let shortened = candidate.replace("fdai", "aip");
    if shortened.len() <= max_len {
        return shortened;
    }
    let hash6 = &sha256_hex(candidate.as_bytes())[..6];
    let sep = if allow_hyphen { "-" } else { "" };
    let keep = max_len.saturating_sub(sep.len() + hash6.len());
    let prefix = shortened
        .get(..keep)
        .unwrap_or(&shortened)
        .trim_end_matches(['-', '_', '.']);
    format!("{prefix}{sep}{hash6}")
}

fn clean_delimited(raw: &str, delim: &str) -> String {
    let mut s = raw.trim().to_ascii_lowercase();
    if !delim.is_empty() {
        let double = format!("{delim}{delim}");
        while s.contains(&double) {
            s = s.replace(&double, delim);
        }
    }
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    s = s
        .trim_matches(|c| c == '-' || c == '_' || c == '.')
        .to_string();
    s
}

fn compose_delimited(parts: &[&str], delim: &str) -> String {
    let joined = parts
        .iter()
        .map(|s| s.trim().trim_matches(|c| c == '-' || c == '_'))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(delim);
    clean_delimited(&joined, delim)
}

fn compose_alnum(parts: &[&str]) -> String {
    parts
        .iter()
        .flat_map(|p| p.chars())
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub struct TemplateContext<'a> {
    pub prefix: &'a str,
    pub org: &'a str,
    pub system: &'a str,
    pub system_short: &'a str,
    pub env: &'a str,
    pub region: &'a str,
    pub type_code: &'a str,
    pub role: &'a str,
    pub workload: &'a str,
    pub mgmt: &'a str,
    pub zone: &'a str,
    pub index: &'a str,
    pub uniq: &'a str,
    pub postfix: &'a str,
}

/// Render a template string such as `{org}-{system}-{type}-{role}-{mgmt}-{zone}`
/// or `{org}-{system}-{role}{index}` with empty-token elision and clean delimiters.
#[must_use]
pub fn render_naming_template(template: &str, ctx: &TemplateContext<'_>, alnum_only: bool, delim: &str) -> String {
    let mut rendered = String::with_capacity(template.len() + 32);
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut key = String::new();
            for tc in chars.by_ref() {
                if tc == '}' {
                    break;
                }
                key.push(tc);
            }
            let val = match key.as_str() {
                "prefix" => ctx.prefix,
                "org" => ctx.org,
                "system" => ctx.system,
                "system_short" => {
                    if !ctx.system_short.is_empty() {
                        ctx.system_short
                    } else {
                        ctx.system
                    }
                }
                "env" => ctx.env,
                "region" => ctx.region,
                "type" => ctx.type_code,
                "role" => ctx.role,
                "workload" => ctx.workload,
                "mgmt" => ctx.mgmt,
                "zone" => ctx.zone,
                "index" => ctx.index,
                "uniq" => ctx.uniq,
                "postfix" => ctx.postfix,
                _ => "",
            };
            rendered.push_str(val);
        } else {
            rendered.push(c);
        }
    }
    if alnum_only {
        compose_alnum(&[rendered.as_str()])
    } else {
        clean_delimited(&rendered, delim)
    }
}

/// Return Azure-reserved fixed resources that cannot be renamed (for transparent UI display).
#[must_use]
pub fn fixed_azure_resources(sel: &BootstrapMatrixSelection) -> Value {
    fixed_azure_resources_with_network(sel, "public")
}

/// Return Azure-reserved fixed resources for the selected network isolation profile.
#[must_use]
pub fn fixed_azure_resources_with_network(
    sel: &BootstrapMatrixSelection,
    network_access_mode: &str,
) -> Value {
    let is_aca = sel.runtime_platform == "container-apps";
    let is_self_hosted_pg = sel.database_placement != "postgres-flex";
    let is_private = network_access_mode != "public";
    let mut items = Vec::new();
    if is_aca && is_self_hosted_pg {
        items.push(json!({
            "resource_type": "Microsoft.Network/privateDnsZones",
            "name": "privatelink.file.core.windows.net",
            "reason": "Azure-reserved Private Link DNS zone name (cannot be customized)",
            "reason_ko": "Azure 예약 Private Link DNS 영역 이름 (변경 불가)",
        }));
    }
    if is_private {
        items.push(json!({
            "resource_type": "Microsoft.Network/privateDnsZones",
            "name": "privatelink.azurecr.io",
            "reason": "Azure-reserved ACR Premium Private Link DNS zone (cannot be customized)",
            "reason_ko": "Azure 예약 ACR Premium Private Link DNS 영역 (변경 불가)",
        }));
        items.push(json!({
            "resource_type": "Microsoft.Network/privateDnsZones",
            "name": "privatelink.vaultcore.azure.net",
            "reason": "Azure-reserved Key Vault Private Link DNS zone (cannot be customized)",
            "reason_ko": "Azure 예약 Key Vault Private Link DNS 영역 (변경 불가)",
        }));
        items.push(json!({
            "resource_type": "Microsoft.Network/privateDnsZones",
            "name": "privatelink.openai.azure.com",
            "reason": "Azure-reserved Azure OpenAI Private Link DNS zone, only when the installation creates an AI account (cannot be customized)",
            "reason_ko": "Azure 예약 Azure OpenAI Private Link DNS 영역. 설치하면서 AI 계정을 만들 때만 사용 (변경 불가)",
        }));
        if !is_self_hosted_pg {
            items.push(json!({
                "resource_type": "Microsoft.Network/privateDnsZones",
                "name": "privatelink.postgres.database.azure.com",
                "reason": "Azure-reserved PostgreSQL Flexible Server Private Link DNS zone (cannot be customized)",
                "reason_ko": "Azure 예약 PostgreSQL Flexible Server Private Link DNS 영역 (변경 불가)",
            }));
        }
        if is_aca && network_access_mode == "full-private" {
            items.push(json!({
                "resource_type": "Microsoft.Network/privateDnsZones",
                "name": format!("privatelink.{}.azurecontainerapps.io", sel.region),
                "reason": "ACA internal-only Private DNS zone (resolves Console FQDN to internal static IP)",
                "reason_ko": "ACA 내부 전용 Private DNS 영역 (콘솔 FQDN을 내부 고정 IP로 해석)",
            }));
        }
    }
    Value::Array(items)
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
    resolve_planned_resources_with_network(
        sel,
        subscription_id,
        explicit_rg,
        explicit_vnet_name,
        explicit_vnet_cidr,
        "public",
        naming,
    )
}

/// Resolve the complete list of Azure resources including Private Endpoint resources for the
/// chosen `network_access_mode` (`"public"`, `"private-backends"`, or `"full-private"`).
#[must_use]
pub fn resolve_planned_resources_with_network(
    sel: &BootstrapMatrixSelection,
    subscription_id: Option<&str>,
    explicit_rg: Option<&str>,
    explicit_vnet_name: Option<&str>,
    explicit_vnet_cidr: Option<&str>,
    network_access_mode: &str,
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

    let custom_pattern = naming.has_pattern_inputs();
    let delim = naming.effective_delimiter();

    let sys = if naming.system_code.is_empty() {
        "fdai"
    } else {
        naming.system_code.as_str()
    };
    let sys_short = if naming.system_short.is_empty() {
        sys.get(..1).unwrap_or("f")
    } else {
        naming.system_short.as_str()
    };

    let build_for = |resource_key: &str,
                     category: &str,
                     type_kind: &str,
                     role: &str,
                     default_zone: &str,
                     index: &str,
                     alnum_only: bool|
     -> String {
        let tc = naming.type_code(type_kind);
        let zone = if !naming.zone_code.is_empty() && (category == "subnet" || naming.templates.contains_key(resource_key) || naming.templates.contains_key(category) || naming.templates.contains_key("default")) {
            naming.zone_code.as_str()
        } else if category == "subnet" {
            default_zone
        } else {
            ""
        };
        let ctx = TemplateContext {
            prefix: naming.prefix.as_str(),
            org: naming.org_code.as_str(),
            system: sys,
            system_short: sys_short,
            env: naming.env_code.as_str(),
            region: region_short.as_str(),
            type_code: tc,
            role,
            workload: naming.workload_code.as_str(),
            mgmt: naming.mgmt_code.as_str(),
            zone,
            index,
            uniq: sub_hash.as_str(),
            postfix: naming.postfix.as_str(),
        };
        // Template lookup priority: exact resource key -> type kind -> category -> default
        let custom_tpl = naming
            .templates
            .get(resource_key)
            .or_else(|| naming.templates.get(type_kind))
            .or_else(|| naming.templates.get(category))
            .or_else(|| {
                if alnum_only {
                    naming.templates.get("alphanumeric")
                } else {
                    naming.templates.get("default")
                }
            });

        if let Some(tpl) = custom_tpl {
            return render_naming_template(tpl, &ctx, alnum_only, delim);
        }

        if alnum_only {
            compose_alnum(&[
                ctx.prefix,
                ctx.org,
                ctx.system,
                ctx.env,
                ctx.workload,
                ctx.type_code,
                ctx.role,
                ctx.mgmt,
                ctx.postfix,
            ])
        } else {
            let eff_zone = if category == "subnet" {
                zone
            } else if !naming.zone_code.is_empty() {
                naming.zone_code.as_str()
            } else {
                ""
            };
            compose_delimited(
                &[
                    ctx.prefix,
                    ctx.org,
                    ctx.system,
                    ctx.type_code,
                    ctx.role,
                    ctx.env,
                    ctx.workload,
                    ctx.mgmt,
                    eff_zone,
                    ctx.postfix,
                ],
                delim,
            )
        }
    };

    let make_row = |key: &str,
                    category: &str,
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
            let max_len = max_len_for_key(key);
            let allow_hyphen = !matches!(key, "acr" | "storage_account" | "aks_nodepool");
            (enforce_length_safety(&pattern_name, max_len, allow_hyphen), String::from("pattern"))
        } else {
            let max_len = max_len_for_key(key);
            let allow_hyphen = !matches!(key, "acr" | "storage_account" | "aks_nodepool");
            (enforce_length_safety(&caf_name, max_len, allow_hyphen), String::from("caf"))
        };
        let (valid, error) = match validate_arm_name_for_key(key, &name) {
            Ok(_) => (true, None),
            Err(code) => (false, Some(code.to_string())),
        };
        PlannedResourceName {
            key: key.to_string(),
            category: category.to_string(),
            resource_type: resource_type.to_string(),
            label: label.to_string(),
            label_ko: label_ko.to_string(),
            name,
            source,
            max_len: max_len_for_key(key),
            global_unique: is_global_unique_key(key),
            valid,
            error,
        }
    };

    let mut rows = Vec::with_capacity(22);

    // 1. Base & Identity
    let caf_rg = default_resource_group_name(&sel.runtime_platform, &sel.region, subscription_id);
    rows.push(make_row(
        "resource_group",
        "foundation",
        "Microsoft.Resources/resourceGroups",
        "Resource group",
        "리소스 그룹",
        caf_rg,
        build_for("resource_group", "default", "rg", "", "", "", false),
        explicit_rg,
    ));

    let is_aca = sel.runtime_platform == "container-apps";
    let is_self_hosted_pg = sel.database_placement != "postgres-flex";
    let is_private = network_access_mode != "public";
    let has_vnet = is_private
        || !is_aca
        || is_self_hosted_pg
        || explicit_vnet_name.is_some_and(|s| !s.trim().is_empty())
        || explicit_vnet_cidr.is_some_and(|s| !s.trim().is_empty())
        || naming.overrides.contains_key("vnet");

    let caf_acr = if sub_hash.is_empty() {
        String::from("crfdaiconsole")
    } else {
        format!("crfdaiconsole{sub_hash}")
    };
    let acr_row = make_row(
        "acr",
        "alphanumeric",
        "Microsoft.ContainerRegistry/registries",
        if is_private {
            "Container Registry (ACR Premium)"
        } else {
            "Container Registry (ACR)"
        },
        if is_private {
            "컨테이너 레지스트리 (ACR Premium)"
        } else {
            "컨테이너 레지스트리 (ACR)"
        },
        caf_acr,
        build_for("acr", "alphanumeric", "acr", "", "", "", true),
        None,
    );
    let resolved_acr_name = acr_row.name.clone();
    rows.push(acr_row);

    // 2. Network & Subnets
    let mut resolved_vnet_for_links = format!("vnet-fdai-{rt_slug}-{region_short}");
    if has_vnet {
        let vnet_row = make_row(
            "vnet",
            "network",
            "Microsoft.Network/virtualNetworks",
            "Virtual Network (VNet)",
            "가상 네트워크 (VNet)",
            format!("vnet-fdai-{rt_slug}-{region_short}"),
            build_for("vnet", "default", "vnet", "", "", "", false),
            explicit_vnet_name,
        );
        resolved_vnet_for_links = vnet_row.name.clone();
        rows.push(vnet_row);

        if is_aca {
            rows.push(make_row(
                "subnet_aca",
                "subnet",
                "Microsoft.Network/virtualNetworks/subnets",
                "ACA infrastructure subnet",
                "ACA 인프라 서브넷",
                String::from("snet-fdai-aca"),
                build_for("subnet_aca", "subnet", "subnet", "app", "pri", "", false),
                None,
            ));
            if is_self_hosted_pg || is_private {
                rows.push(make_row(
                    "subnet_pe",
                    "subnet",
                    "Microsoft.Network/virtualNetworks/subnets",
                    "Private Endpoint subnet",
                    "Private Endpoint 서브넷",
                    String::from("snet-fdai-pe"),
                    build_for("subnet_pe", "subnet", "subnet", "pe", "pri", "", false),
                    None,
                ));
            }
        } else {
            rows.push(make_row(
                "subnet_aks",
                "subnet",
                "Microsoft.Network/virtualNetworks/subnets",
                "AKS node subnet",
                "AKS 노드 서브넷",
                String::from("snet-fdai-aks"),
                build_for("subnet_aks", "subnet", "subnet", "aks", "pri", "", false),
                None,
            ));
            if is_private {
                rows.push(make_row(
                    "subnet_pe",
                    "subnet",
                    "Microsoft.Network/virtualNetworks/subnets",
                    "Private Endpoint subnet",
                    "Private Endpoint 서브넷",
                    String::from("snet-fdai-pe"),
                    build_for("subnet_pe", "subnet", "subnet", "pe", "pri", "", false),
                    None,
                ));
            }
        }
    }
    if is_private {
        rows.push(make_row(
            "subnet_probe",
            "subnet",
            "Microsoft.Network/virtualNetworks/subnets",
            "Outbound test subnet (temporary)",
            "아웃바운드 시험 서브넷 (임시)",
            String::from("snet-fdai-probe"),
            build_for("subnet_probe", "subnet", "subnet", "probe", "pri", "", false),
            None,
        ));
        rows.push(make_row(
            "pe_acr",
            "network",
            "Microsoft.Network/privateEndpoints",
            "ACR Private Endpoint",
            "ACR Private Endpoint",
            format!("pep-{resolved_acr_name}-acr"),
            build_for("pe_acr", "default", "pe", "acr", "", "", false),
            None,
        ));
        rows.push(make_row(
            "pe_acr_psc",
            "network",
            "Microsoft.Network/privateEndpoints/privateLinkServiceConnections",
            "ACR Private Service Connection",
            "ACR Private Service 연결",
            format!("psc-{resolved_acr_name}-acr"),
            build_for("pe_acr_psc", "default", "psc", "acr", "", "", false),
            None,
        ));
        rows.push(make_row(
            "dns_link_acr",
            "network",
            "Microsoft.Network/privateDnsZones/virtualNetworkLinks",
            "ACR Private DNS VNet Link",
            "ACR Private DNS VNet 링크",
            format!("link-{resolved_vnet_for_links}-acr"),
            build_for("dns_link_acr", "default", "dnslink", "acr", "", "", false),
            None,
        ));
    }

    let caf_kv = if sub_hash.is_empty() {
        format!("kv-fdai-{region_short}")
    } else {
        format!("kv-fdai-{region_short}-{sub_hash}")
    };
    let kv_row = make_row(
        "key_vault",
        "foundation",
        "Microsoft.KeyVault/vaults",
        "Key Vault",
        "Key Vault",
        caf_kv,
        build_for("key_vault", "default", "kv", "", "", "", false),
        None,
    );
    let resolved_kv_name = kv_row.name.clone();
    rows.push(kv_row);
    if is_private {
        rows.push(make_row(
            "pe_key_vault",
            "network",
            "Microsoft.Network/privateEndpoints",
            "Key Vault Private Endpoint",
            "Key Vault Private Endpoint",
            format!("pep-{resolved_kv_name}-kv"),
            build_for("pe_key_vault", "default", "pe", "kv", "", "", false),
            None,
        ));
        rows.push(make_row(
            "pe_key_vault_psc",
            "network",
            "Microsoft.Network/privateEndpoints/privateLinkServiceConnections",
            "Key Vault Private Service Connection",
            "Key Vault Private Service 연결",
            format!("psc-{resolved_kv_name}-kv"),
            build_for("pe_key_vault_psc", "default", "psc", "kv", "", "", false),
            None,
        ));
        rows.push(make_row(
            "dns_link_key_vault",
            "network",
            "Microsoft.Network/privateDnsZones/virtualNetworkLinks",
            "Key Vault Private DNS VNet Link",
            "Key Vault Private DNS VNet 링크",
            format!("link-{resolved_vnet_for_links}-kv"),
            build_for("dns_link_key_vault", "default", "dnslink", "kv", "", "", false),
            None,
        ));
    }

    let caf_ai = if sub_hash.is_empty() {
        format!("oai-fdai-{region_short}")
    } else {
        format!("oai-fdai-{region_short}-{sub_hash}")
    };
    let ai_row = make_row(
        "ai_account",
        "foundation",
        "Microsoft.CognitiveServices/accounts",
        "Azure OpenAI account (only if no usable one exists)",
        "Azure OpenAI 계정 (쓸 수 있는 계정이 없을 때만)",
        caf_ai,
        build_for("ai_account", "default", "oai", "", "", "", false),
        None,
    );
    let resolved_ai_name = ai_row.name.clone();
    rows.push(ai_row);
    if is_private {
        rows.push(make_row(
            "pe_ai",
            "network",
            "Microsoft.Network/privateEndpoints",
            "Azure OpenAI Private Endpoint",
            "Azure OpenAI Private Endpoint",
            format!("pep-{resolved_ai_name}-ai"),
            build_for("pe_ai", "default", "pe", "ai", "", "", false),
            None,
        ));
    }

    // 3. Runtime Compute (ACA or AKS) + Observability
    rows.push(make_row(
        "log_analytics",
        "observability",
        "Microsoft.OperationalInsights/workspaces",
        "Log Analytics Workspace",
        "Log Analytics 작업 영역",
        format!("log-fdai-console-{region_short}"),
        build_for("log_analytics", "default", "law", "", "", "", false),
        None,
    ));
    rows.push(make_row(
        "app_insights",
        "observability",
        "Microsoft.Insights/components",
        "Application Insights",
        "Application Insights",
        format!("appi-fdai-console-{region_short}"),
        build_for("app_insights", "default", "appi", "", "", "", false),
        None,
    ));
    if is_aca {
        rows.push(make_row(
            "aca_env",
            "aca",
            "Microsoft.App/managedEnvironments",
            "Container Apps Environment",
            "Container Apps 환경",
            format!("cae-fdai-console-{region_short}"),
            build_for("aca_env", "container_app", "cae", "", "", "", false),
            None,
        ));
        rows.push(make_row(
            "ca_console",
            "aca",
            "Microsoft.App/containerApps",
            "Console web app",
            "콘솔 웹 앱",
            String::from("ca-fdai-console-v1"),
            build_for("ca_console", "container_app", "ca", "web", "", "1", false),
            None,
        ));
        rows.push(make_row(
            "ca_operator",
            "aca",
            "Microsoft.App/containerApps",
            "Operator API service app",
            "오퍼레이터 API 서비스 앱",
            String::from("ca-fdai-operator-api"),
            build_for("ca_operator", "container_app", "ca", "ops", "", "1", false),
            None,
        ));
        rows.push(make_row(
            "ca_core",
            "aca",
            "Microsoft.App/containerApps",
            "Core control-plane app",
            "코어 컨트롤플레인 앱",
            String::from("ca-fdai-core"),
            build_for("ca_core", "container_app", "ca", "core", "", "1", false),
            None,
        ));
        if is_self_hosted_pg {
            rows.push(make_row(
                "ca_postgres",
                "aca",
                "Microsoft.App/containerApps",
                "Self-hosted PostgreSQL app",
                "자체 호스팅 PostgreSQL 앱",
                String::from("ca-fdai-postgres"),
                build_for("ca_postgres", "container_app", "ca", "pg", "", "1", false),
                None,
            ));
            rows.push(make_row(
                "caj_pg_migrate",
                "aca",
                "Microsoft.App/jobs",
                "PostgreSQL migration job",
                "PostgreSQL 마이그레이션 Job",
                String::from("caj-fdai-pg-migrate"),
                build_for("caj_pg_migrate", "container_app", "caj", "mig", "", "", false),
                None,
            ));
            let caf_sa = if sub_hash.is_empty() {
                String::from("stfdaipgnfs")
            } else {
                format!("stfdaipgnfs{sub_hash}")
            };
            let sa_row = make_row(
                "storage_account",
                "alphanumeric",
                "Microsoft.Storage/storageAccounts",
                "NFS Storage Account",
                "NFS 스토리지 계정",
                caf_sa,
                build_for("storage_account", "alphanumeric", "storage", "", "", "", true),
                None,
            );
            let sa_name = sa_row.name.clone();
            rows.push(sa_row);
            rows.push(make_row(
                "storage_share",
                "storage",
                "Microsoft.Storage/storageAccounts/fileServices/shares",
                "NFS File Share",
                "NFS 파일 공유",
                String::from("fdai-pgdata"),
                build_for("storage_share", "default", "share", "pgdata", "", "", false),
                None,
            ));
            rows.push(make_row(
                "pe_file",
                "network",
                "Microsoft.Network/privateEndpoints",
                "Storage Private Endpoint",
                "스토리지 Private Endpoint",
                format!("pep-{sa_name}-file"),
                build_for("pe_file", "default", "pe", "file", "", "", false),
                None,
            ));
            rows.push(make_row(
                "pe_file_psc",
                "network",
                "Microsoft.Network/privateEndpoints/privateLinkServiceConnections",
                "Storage Private Service Connection",
                "스토리지 Private Service 연결",
                format!("psc-{sa_name}-file"),
                build_for("pe_file_psc", "default", "psc", "file", "", "", false),
                None,
            ));
            rows.push(make_row(
                "private_dns_link",
                "network",
                "Microsoft.Network/privateDnsZones/virtualNetworkLinks",
                "Private DNS VNet Link",
                "Private DNS VNet 링크",
                format!("link-{resolved_vnet_for_links}"),
                build_for("private_dns_link", "default", "dnslink", "file", "", "", false),
                None,
            ));
        }
        if !is_self_hosted_pg && is_private {
            rows.push(make_row(
                "caj_pg_migrate",
                "aca",
                "Microsoft.App/jobs",
                "PostgreSQL VNet migration job",
                "PostgreSQL VNet 마이그레이션 Job",
                String::from("caj-fdai-pg-migrate"),
                build_for("caj_pg_migrate", "container_app", "caj", "mig", "", "", false),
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
            "aks",
            "Microsoft.ContainerService/managedClusters",
            "AKS cluster",
            "AKS 클러스터",
            caf_aks,
            build_for("aks_cluster", "default", "aks", "", "", "", false),
            None,
        ));
        let caf_aks_node_rg = if sub_hash.is_empty() {
            format!("rg-fdai-aks-nodes-{region_short}")
        } else {
            format!("rg-fdai-aks-nodes-{region_short}-{sub_hash}")
        };
        rows.push(make_row(
            "aks_node_rg",
            "aks",
            "Microsoft.Resources/resourceGroups",
            "AKS managed node resource group",
            "AKS 노드 리소스 그룹",
            caf_aks_node_rg,
            build_for("aks_node_rg", "default", "aksnode", "node", "", "", false),
            None,
        ));
        // AKS Linux node pool names: lowercase alphanumeric, start with letter, max 12 chars.
        let pat_nodepool_raw = if naming.templates.contains_key("aks_nodepool") {
            build_for("aks_nodepool", "alphanumeric", "aks", "np", "", "1", true)
        } else {
            let candidate = compose_alnum(&["np", sys]);
            let truncated: String = candidate.chars().take(12).collect();
            if truncated.is_empty() || !truncated.as_bytes()[0].is_ascii_lowercase() {
                String::from("nodepool1")
            } else {
                truncated
            }
        };
        rows.push(make_row(
            "aks_nodepool",
            "aks",
            "Microsoft.ContainerService/managedClusters/agentPools",
            "AKS system node pool",
            "AKS 시스템 노드 풀",
            String::from("nodepool1"),
            pat_nodepool_raw,
            None,
        ));
    }

    // 4. Managed Database
    if !is_self_hosted_pg {
        let caf_pg = if sub_hash.is_empty() {
            format!("psql-fdai-console-{region_short}")
        } else {
            format!("psql-fdai-console-{region_short}-{sub_hash}")
        };
        let pg_row = make_row(
            "postgres",
            "database",
            "Microsoft.DBforPostgreSQL/flexibleServers",
            "PostgreSQL Flexible Server",
            "PostgreSQL Flexible Server",
            caf_pg,
            build_for("postgres", "default", "postgres", "", "", "", false),
            None,
        );
        let pg_name = pg_row.name.clone();
        rows.push(pg_row);
        if is_private {
            rows.push(make_row(
                "pe_postgres",
                "network",
                "Microsoft.Network/privateEndpoints",
                "PostgreSQL Private Endpoint",
                "PostgreSQL Private Endpoint",
                format!("pep-{pg_name}-pg"),
                build_for("pe_postgres", "default", "pe", "pg", "", "", false),
                None,
            ));
            rows.push(make_row(
                "pe_postgres_psc",
                "network",
                "Microsoft.Network/privateEndpoints/privateLinkServiceConnections",
                "PostgreSQL Private Service Connection",
                "PostgreSQL Private Service 연결",
                format!("psc-{pg_name}-pg"),
                build_for("pe_postgres_psc", "default", "psc", "pg", "", "", false),
                None,
            ));
            rows.push(make_row(
                "dns_link_postgres",
                "network",
                "Microsoft.Network/privateDnsZones/virtualNetworkLinks",
                "PostgreSQL Private DNS VNet Link",
                "PostgreSQL Private DNS VNet 링크",
                format!("link-{resolved_vnet_for_links}-pg"),
                build_for("dns_link_postgres", "default", "dnslink", "pg", "", "", false),
                None,
            ));
        }
    }

    // 5. Identities & Entra App
    rows.push(make_row(
        "uami_console",
        "identity",
        "Microsoft.ManagedIdentity/userAssignedIdentities",
        "Console Managed Identity",
        "콘솔 관리 ID",
        format!("id-fdai-console-{region_short}"),
        build_for("uami_console", "default", "uami", "console", "", "", false),
        None,
    ));
    rows.push(make_row(
        "uami_operator",
        "identity",
        "Microsoft.ManagedIdentity/userAssignedIdentities",
        "Operator API Managed Identity",
        "오퍼레이터 API 관리 ID",
        format!("id-fdai-operator-api-{region_short}"),
        build_for("uami_operator", "default", "uami", "operator", "", "", false),
        None,
    ));
    rows.push(make_row(
        "uami_core",
        "identity",
        "Microsoft.ManagedIdentity/userAssignedIdentities",
        "Core Observer Managed Identity",
        "코어 관찰자 관리 ID",
        format!("id-fdai-core-observer-{region_short}"),
        build_for("uami_core", "default", "uami", "core", "", "", false),
        None,
    ));
    let caf_entra = if sub_hash.is_empty() {
        format!("fdai-console-{rt_slug}")
    } else {
        format!("fdai-console-{rt_slug}-{sub_hash}")
    };
    rows.push(make_row(
        "entra_app",
        "identity",
        "Microsoft.Graph/applications",
        "Entra ID App Registration",
        "Entra ID 앱 등록",
        caf_entra,
        build_for("entra_app", "default", "entra", "console", "", "", false),
        None,
    ));

    // Reject duplicate names among sibling resources of the same Azure resource type
    // (e.g. duplicate Container App names, duplicate subnet names, duplicate RGs, or duplicate UAMIs).
    let mut seen_by_type: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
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

/// Naming flags for the command that the review shows. They name every resource, as the real run does,
/// because no single flag carries the environment code or the templates.
#[must_use]
pub fn format_equivalent_cli_naming_suffix(naming: &NamingConvention, planned: &[PlannedResourceName]) -> String {
    let mut argv = Vec::new();
    // An invalid name is shown in the name table, and such a plan cannot start.
    if append_naming_cli_args(&mut argv, naming, planned).is_err() {
        return String::new();
    }
    argv.iter().map(|a| format!(" {a}")).collect()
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

/// Convert ALL resolved planned resources into strict shell-free CLI flags for `deploy-console-azure.sh`.
/// Every single generated resource is passed explicitly so the script never drifts from the approved preview.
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
    // The installer names a few resources that are not in `planned`: the agent identity, and the connection
    // and DNS link of the Azure OpenAI endpoint. It needs the abbreviations for them.
    let codes: Vec<String> = ["uami", "psc", "dnslink"]
        .into_iter()
        .filter_map(|kind| naming.type_codes.get(kind).map(|code| format!("{kind}={code}")))
        .collect();
    if !codes.is_empty() {
        argv.push(String::from("--naming-type-codes"));
        argv.push(codes.join(","));
    }
    for row in planned {
        if !row.valid {
            return Err("invalid_azure_resource_name");
        }
        let validated_name = validate_arm_name_for_key(&row.key, &row.name)?;
        let flag = match row.key.as_str() {
            // resource_group and vnet are forwarded separately by BootstrapExecTarget
            "resource_group" | "vnet" => continue,
            "acr" => "--acr-name",
            "storage_account" => "--storage-account",
            "storage_share" => "--storage-share",
            "aks_cluster" => "--aks-cluster",
            "aks_node_rg" => "--aks-node-rg",
            "aks_nodepool" => "--aks-nodepool-name",
            "log_analytics" => "--law-name",
            "app_insights" => "--appi-name",
            "aca_env" => "--env-name",
            "subnet_aca" => "--subnet-aca-name",
            "subnet_pe" => "--subnet-pe-name",
            "subnet_aks" => "--subnet-aks-name",
            "subnet_probe" => "--subnet-probe-name",
            "postgres" => "--pg-server-name",
            "uami_console" => "--uami-console-name",
            "uami_operator" => "--uami-operator-name",
            "uami_core" => "--uami-core-name",
            "uami_agent" => "--uami-agent-name",
            "entra_app" => "--entra-app-name",
            "ca_console" => "--ca-console-name",
            "ca_operator" => "--ca-operator-name",
            "ca_core" => "--ca-core-name",
            "ca_postgres" => "--ca-postgres-name",
            "caj_pg_migrate" => "--caj-migrate-name",
            "pe_file" => "--pe-file-name",
            "pe_file_psc" => "--pe-psc-name",
            "private_dns_link" => "--dns-link-name",
            "pe_acr" => "--pe-acr-name",
            "pe_acr_psc" => "--pe-acr-psc-name",
            "dns_link_acr" => "--dns-link-acr-name",
            "key_vault" => "--key-vault-name",
            "pe_key_vault" => "--pe-kv-name",
            "pe_key_vault_psc" => "--pe-kv-psc-name",
            "dns_link_key_vault" => "--dns-link-kv-name",
            "ai_account" => "--ai-account-name",
            "pe_ai" => "--pe-ai-name",
            "pe_postgres" => "--pe-pg-name",
            "pe_postgres_psc" => "--pe-pg-psc-name",
            "dns_link_postgres" => "--dns-link-pg-name",
            _ => continue,
        };
        argv.push(String::from(flag));
        argv.push(validated_name);
    }
    Ok(())
}

/// Appends network isolation and custom naming CLI arguments for `deploy-lifecycle-hub-azure.sh`.
pub fn append_lifecycle_hub_network_and_naming_args(
    argv: &mut Vec<String>,
    target: &crate::hub_bootstrap_exec::LifecycleHubExecTarget<'_>,
) -> Result<(), &'static str> {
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
        "container-apps",
        &net_mode,
    )?;
    if net_mode != "public" {
        argv.push(String::from("--network-mode"));
        argv.push(net_mode.clone());
        if target.database_placement.eq_ignore_ascii_case("postgres-flex")
            || target.database_placement.eq_ignore_ascii_case("managed")
        {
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
            if let Some(raw_cidrs) = target.allowed_cidrs.map(str::trim).filter(|s| !s.is_empty()) {
                let valid_cidrs =
                    crate::hub_bootstrap_validation::validate_optional_cidr_list(raw_cidrs)?;
                if !valid_cidrs.is_empty() {
                    argv.push(String::from("--allowed-cidrs"));
                    argv.push(valid_cidrs);
                }
            }
        }
    }
    if target.naming.is_some_and(NamingConvention::is_custom_active) {
        argv.push(String::from("--allow-custom-naming"));
        if let Some(planned) = target.planned_resources {
            for row in planned {
                if !row.valid {
                    return Err("invalid_azure_resource_name");
                }
                let validated_name = validate_arm_name_for_key(&row.key, &row.name)?;
                let flag = match row.key.as_str() {
                    "acr" => "--acr-name",
                    "storage_account" => "--storage-account",
                    "storage_share" => "--storage-share",
                    "log_analytics" => "--law-name",
                    "app_insights" => "--appi-name",
                    "aca_env" => "--env-name",
                    "postgres" => "--pg-server-name",
                    "subnet_aca" => "--subnet-aca-name",
                    "subnet_pe" => "--subnet-pe-name",
                    "subnet_probe" => "--subnet-probe-name",
                    _ => continue,
                };
                argv.push(String::from(flag));
                argv.push(validated_name);
            }
        }
    }
    Ok(())
}

/// Appends network mode and allowed CIDRs flags for `--bind-entra-only` Lifecycle Hub verification.
pub fn append_lifecycle_hub_bind_entra_network_args(
    argv: &mut Vec<String>,
    target: &crate::hub_bootstrap_exec::LifecycleHubExecTarget<'_>,
) -> Result<(), &'static str> {
    let mut internal = false;
    if let Some(raw_net) = target.network_access_mode.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_net = crate::hub_bootstrap_validation::validate_network_access_mode(raw_net)?;
        internal = target.egress.cloned().unwrap_or_default().internal_ingress(&valid_net);
        if valid_net != "public" {
            argv.push(String::from("--network-mode"));
            argv.push(valid_net);
        }
    }
    if !internal {
        if let Some(raw_cidrs) = target.allowed_cidrs.map(str::trim).filter(|s| !s.is_empty()) {
            let valid_cidrs = crate::hub_bootstrap_validation::validate_optional_cidr_list(raw_cidrs)?;
            if !valid_cidrs.is_empty() {
                argv.push(String::from("--allowed-cidrs"));
                argv.push(valid_cidrs);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod key_vault_tests {
    use super::*;

    fn planned(naming: &NamingConvention, mode: &str, subscription: Option<&str>) -> BTreeMap<String, String> {
        let sel = BootstrapMatrixSelection {
            runtime_platform: String::from("aks"),
            database_placement: String::from("postgres-aks"),
            deployment_mode: String::from("production"),
            region: String::from("koreacentral"),
        };
        let rows = resolve_planned_resources_with_network(&sel, subscription, None, Some("vnet-a"), None, mode, naming);
        assert!(rows.iter().all(|r| r.valid), "{rows:#?}");
        rows.into_iter().map(|r| (r.key, r.name)).collect()
    }

    #[test]
    fn default_and_pattern_names_match_the_installer_contract() {
        let sub = "00000000-1111-2222-3333-444444444444";
        let caf = planned(&NamingConvention::default(), "full-private", Some(sub));
        let vault = &caf["key_vault"];
        assert!(vault.starts_with("kv-fdai-krc-") && vault.len() == 18, "{vault}");
        assert_eq!(caf["pe_key_vault"], format!("pep-{vault}-kv"));
        assert_eq!(caf["pe_key_vault_psc"], format!("psc-{vault}-kv"));
        assert_eq!(caf["dns_link_key_vault"], "link-vnet-a-kv");
        assert!(!planned(&NamingConvention::default(), "public", Some(sub)).contains_key("pe_key_vault"));

        let naming = NamingConvention {
            mode: String::from("custom"),
            org_code: String::from("acme1"),
            system_code: String::from("fdai"),
            env_code: String::from("prd"),
            ..NamingConvention::default()
        };
        let pattern = planned(&naming, "private-backends", Some(sub));
        assert_eq!(pattern["key_vault"], "acme1-fdai-kv-prd");
        assert_eq!(pattern["pe_key_vault"], "acme1-fdai-pep-kv-prd");

        // An abbreviation reaches every subnet, also the temporary one of the network test.
        for (runtime, database, workload) in [
            ("container-apps", "postgres-flex", "subnet_aca"),
            ("aks", "postgres-aks", "subnet_aks"),
        ] {
            let sel = BootstrapMatrixSelection {
                runtime_platform: String::from(runtime),
                database_placement: String::from(database),
                deployment_mode: String::from("production"),
                region: String::from("koreacentral"),
            };
            for (naming, prefix) in [
                (NamingConvention::default(), "snet-fdai-"),
                (NamingConvention { type_codes: BTreeMap::from([(String::from("subnet"), String::from("sbn")), (String::from("uami"), String::from("mi"))]), ..NamingConvention::default() }, "fdai-sbn-"),
            ] {
                let rows = resolve_planned_resources_with_network(&sel, Some(sub), None, None, None, "private-backends", &naming);
                let subnets: Vec<_> = rows.iter().filter(|r| r.category == "subnet").collect();
                assert_eq!(subnets.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), [workload, "subnet_pe", "subnet_probe"]);
                assert!(subnets.iter().all(|r| r.name.starts_with(prefix)), "{subnets:?}");
                let mut argv = Vec::new();
                append_naming_cli_args(&mut argv, &naming, &rows).unwrap();
                let custom = !naming.type_codes.is_empty();
                assert_eq!(argv.windows(2).any(|w| w == ["--subnet-probe-name", "fdai-sbn-probe-pri"]), custom);
                assert_eq!(argv.windows(2).any(|w| w == ["--naming-type-codes", "uami=mi"]), custom);
            }
        }

        let long = NamingConvention { org_code: String::from("contoso-holdings"), ..naming.clone() };
        let shortened = planned(&long, "private-backends", Some(sub));
        assert!(shortened["key_vault"].len() <= 24);

        let rows = resolve_planned_resources_with_network(
            &BootstrapMatrixSelection {
                runtime_platform: String::from("container-apps"),
                database_placement: String::from("postgres-aca"),
                deployment_mode: String::from("production"),
                region: String::from("koreacentral"),
            },
            Some(sub), None, None, None, "private-backends", &naming,
        );
        let mut argv = Vec::new();
        append_naming_cli_args(&mut argv, &naming, &rows).unwrap();
        for (flag, value) in [
            ("--key-vault-name", "acme1-fdai-kv-prd"),
            ("--pe-kv-name", "acme1-fdai-pep-kv-prd"),
            ("--pe-kv-psc-name", "acme1-fdai-psc-kv-prd"),
            ("--dns-link-kv-name", "acme1-fdai-link-kv-prd"),
        ] {
            assert!(argv.windows(2).any(|w| w == [flag, value]), "{flag} {value} missing in {argv:?}");
        }
    }
}
