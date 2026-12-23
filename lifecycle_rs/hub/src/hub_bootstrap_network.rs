//! Network isolation & Private Endpoint payload parsing and decision extraction
//! for Lifecycle Hub `/setup` (`hub_bootstrap`).

use super::*;

pub(super) struct NetworkDefaults {
    pub network_access_mode: String,
    pub private_dns_mode: String,
    pub private_dns_resource_group: Option<String>,
    pub console_allowed_cidrs: Option<String>,
}

pub(super) fn load_network_defaults_from_env() -> NetworkDefaults {
    NetworkDefaults {
        network_access_mode: std::env::var("FDAI_BOOTSTRAP_NETWORK_MODE")
            .ok()
            .and_then(|s| validate_network_access_mode(&s).ok())
            .unwrap_or_else(|| String::from("public")),
        private_dns_mode: std::env::var("FDAI_BOOTSTRAP_PRIVATE_DNS_MODE")
            .ok()
            .and_then(|s| validate_private_dns_mode(&s).ok())
            .unwrap_or_else(|| String::from("auto")),
        private_dns_resource_group: std::env::var("FDAI_BOOTSTRAP_PRIVATE_DNS_RG")
            .ok()
            .and_then(|s| validate_azure_resource_group(&s).ok())
            .filter(|s| !s.is_empty()),
        console_allowed_cidrs: std::env::var("FDAI_BOOTSTRAP_CONSOLE_ALLOWED_CIDRS")
            .ok()
            .and_then(|s| validate_optional_cidr_list(&s).ok())
            .filter(|s| !s.is_empty()),
    }
}

pub(super) fn apply_network_target_fields(
    guard: &mut BootstrapSessionState,
    payload: &Map<String, Value>,
    runtime_platform: &str,
) -> Result<(), &'static str> {
    if let Some(raw_net) = payload.get("network_access_mode") {
        guard.network_access_mode = if raw_net.is_null() {
            String::from("public")
        } else if let Some(raw) = raw_net.as_str() {
            validate_network_access_mode(raw)?
        } else {
            return Err("invalid_network_access_mode");
        };
    }
    if let Some(raw_dns_mode) = payload.get("private_dns_mode") {
        guard.private_dns_mode = if raw_dns_mode.is_null() {
            String::from("auto")
        } else if let Some(raw) = raw_dns_mode.as_str() {
            validate_private_dns_mode(raw)?
        } else {
            return Err("invalid_private_dns_mode");
        };
    }
    if let Some(raw_dns_rg) = payload.get("private_dns_resource_group") {
        guard.private_dns_resource_group = if raw_dns_rg.is_null() {
            None
        } else if let Some(raw) = raw_dns_rg.as_str() {
            let valid = validate_azure_resource_group(raw)?;
            if valid.is_empty() { None } else { Some(valid) }
        } else {
            return Err("invalid_resource_group");
        };
    }
    if let Some(raw_cidrs) = payload.get("console_allowed_cidrs") {
        guard.console_allowed_cidrs = if raw_cidrs.is_null() {
            None
        } else if let Some(raw) = raw_cidrs.as_str() {
            let valid = validate_optional_cidr_list(raw)?;
            if valid.is_empty() { None } else { Some(valid) }
        } else {
            return Err("invalid_console_allowed_cidrs");
        };
    }
    if guard.network_access_mode != "private-backends" {
        guard.console_allowed_cidrs = None;
    }
    validate_vnet_cidr_for_network_mode(
        guard.vnet_cidr.as_deref(),
        runtime_platform,
        &guard.network_access_mode,
    )?;
    if guard.network_access_mode != "public"
        && guard.private_dns_mode == "existing"
        && guard
            .private_dns_resource_group
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
    {
        return Err("private_dns_resource_group_required");
    }
    Ok(())
}

pub(super) struct DecisionNetworkFields {
    pub network_access_mode: String,
    pub private_dns_mode: String,
    pub private_dns_resource_group: Option<String>,
    pub console_allowed_cidrs: Option<String>,
}

pub(super) fn extract_decision_network_fields(
    review: &Value,
    guard: &BootstrapSessionState,
) -> DecisionNetworkFields {
    let target = review.get("target");
    let field = |k: &str| {
        target
            .and_then(|t| t.get(k))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let nullable_field = |k: &str, fallback: &Option<String>| -> Option<String> {
        match target.and_then(|t| t.get(k)) {
            Some(Value::Null) => None,
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
            Some(Value::String(_)) => None,
            _ => fallback.clone(),
        }
    };
    let network_access_mode =
        field("network_access_mode").unwrap_or_else(|| guard.network_access_mode.clone());
    DecisionNetworkFields {
        private_dns_mode: field("private_dns_mode")
            .unwrap_or_else(|| guard.private_dns_mode.clone()),
        private_dns_resource_group: nullable_field(
            "private_dns_resource_group",
            &guard.private_dns_resource_group,
        ),
        console_allowed_cidrs: if network_access_mode == "private-backends" {
            nullable_field("console_allowed_cidrs", &guard.console_allowed_cidrs)
        } else {
            None
        },
        network_access_mode,
    }
}
