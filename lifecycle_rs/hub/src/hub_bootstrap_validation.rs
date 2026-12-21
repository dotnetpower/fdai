//! Input validation and plan-detail builders for Lifecycle Hub `/setup` bootstrap.

use crate::hub_bootstrap::BootstrapMatrixSelection;
use crate::hub_state::sha256_hex;

pub fn validate_bootstrap_edition(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::from("lite-observe-alert"));
    }
    if let Some(canonical) = fdai_contracts::console_menu_catalog::normalize_edition_id(trimmed) {
        return Ok(canonical.to_string());
    }
    if fdai_contracts::console_menu_catalog::is_valid_stencil_slug(trimmed) {
        return Ok(trimmed.to_string());
    }
    Err("invalid_bootstrap_edition")
}

pub fn validate_bootstrap_lang(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed == "en" {
        return Ok(String::from("en"));
    }
    if trimmed == "ko" {
        return Ok(String::from("ko"));
    }
    Err("invalid_bootstrap_lang")
}

/// Validate an optional canonical SemVer release version (empty means "latest published").
pub fn validate_release_version(raw: &str) -> Result<String, &'static str> {
    let t = raw.trim().trim_start_matches(['v', 'V']);
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.len() > 64 {
        return Err("invalid_release_version");
    }
    let (core, suffix) = match t.find(['-', '+']) {
        Some(idx) => (&t[..idx], &t[idx + 1..]),
        None => (t, ""),
    };
    let mut parts = core.split('.');
    let Some(maj) = parts.next() else { return Err("invalid_release_version"); };
    let Some(min) = parts.next() else { return Err("invalid_release_version"); };
    let Some(pat) = parts.next() else { return Err("invalid_release_version"); };
    if parts.next().is_some()
        || maj.is_empty()
        || min.is_empty()
        || pat.is_empty()
        || !maj.bytes().all(|b| b.is_ascii_digit())
        || !min.bytes().all(|b| b.is_ascii_digit())
        || !pat.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("invalid_release_version");
    }
    if !suffix.is_empty()
        && !suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
    {
        return Err("invalid_release_version");
    }
    Ok(t.to_string())
}

/// Validate an optional release channel (`RELEASE`, `RELEASE_CANDIDATE`, or `DEV`).
pub fn validate_release_channel(raw: &str) -> Result<String, &'static str> {
    let t = raw.trim().to_ascii_uppercase();
    match t.as_str() {
        "" => Ok(String::new()),
        "RELEASE" | "RELEASE_CANDIDATE" | "DEV" => Ok(t),
        "RC" => Ok(String::from("RELEASE_CANDIDATE")),
        _ => Err("invalid_release_channel"),
    }
}

/// Validate an optional VNet name (empty means "use the generated default").
pub fn validate_vnet_name(raw: &str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let ok = t.len() <= 64
        && t.as_bytes()[0].is_ascii_alphanumeric()
        && t.as_bytes()[t.len() - 1].is_ascii_alphanumeric()
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if ok {
        Ok(t.to_string())
    } else {
        Err("invalid_vnet_name")
    }
}

/// Validate an optional VNet CIDR (empty means "auto-select a free /24").
/// Must be a canonical private IPv4 network between /16 and /25.
pub fn validate_vnet_cidr(raw: &str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let (addr, len) = t.split_once('/').ok_or("invalid_vnet_cidr")?;
    let ip: std::net::Ipv4Addr = addr.parse().map_err(|_| "invalid_vnet_cidr")?;
    let len: u32 = len.parse().map_err(|_| "invalid_vnet_cidr")?;
    if !(16..=25).contains(&len) {
        return Err("invalid_vnet_cidr");
    }
    let o = ip.octets();
    let private =
        o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168);
    let host_mask = u32::MAX >> len;
    if !private || (u32::from(ip) & host_mask) != 0 {
        return Err("invalid_vnet_cidr");
    }
    Ok(format!("{ip}/{len}"))
}

pub fn validate_azure_resource_group(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 90
        || !trimmed.as_bytes()[0].is_ascii_alphanumeric()
        || trimmed.ends_with('.')
        || trimmed.contains("..")
    {
        return Err("invalid_resource_group");
    }
    let valid_chars = trimmed.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'(' | b')')
    });
    if !valid_chars {
        return Err("invalid_resource_group");
    }
    Ok(trimmed.to_string())
}

pub fn validate_azure_subscription_id(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 128
        || !trimmed.as_bytes()[0].is_ascii_alphanumeric()
        || trimmed.contains("..")
    {
        return Err("invalid_subscription_id");
    }
    let valid_chars = trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if !valid_chars {
        return Err("invalid_subscription_id");
    }
    Ok(trimmed.to_string())
}

#[must_use]
pub fn default_resource_group_name(
    runtime_platform: &str,
    region: &str,
    subscription_id: Option<&str>,
) -> String {
    let runtime_slug = if runtime_platform.eq_ignore_ascii_case("container-apps")
        || runtime_platform.eq_ignore_ascii_case("aca")
    {
        "aca"
    } else {
        "aks"
    };
    let clean_region = region.trim().to_ascii_lowercase();
    let region_slug = if clean_region.is_empty() {
        "westus3"
    } else {
        clean_region.as_str()
    };
    if let Some(sub_id) = subscription_id.map(str::trim).filter(|s| !s.is_empty()) {
        let sub_hash = &sha256_hex(sub_id.as_bytes())[..6];
        format!("rg-fdai-{runtime_slug}-{region_slug}-{sub_hash}")
    } else {
        format!("rg-fdai-{runtime_slug}-{region_slug}")
    }
}

#[must_use]
pub fn build_bootstrap_plan_details(
    sel: &BootstrapMatrixSelection,
    release_hub_url: &str,
) -> Vec<String> {
    let default_rg = default_resource_group_name(&sel.runtime_platform, &sel.region, None);
    build_bootstrap_plan_details_with_target(sel, &default_rg, "auto", None, release_hub_url)
}

#[must_use]
pub fn build_bootstrap_plan_details_with_target(
    sel: &BootstrapMatrixSelection,
    resource_group: &str,
    resource_group_mode: &str,
    subscription_name: Option<&str>,
    release_hub_url: &str,
) -> Vec<String> {
    build_bootstrap_plan_details_with_network(
        sel,
        resource_group,
        resource_group_mode,
        subscription_name,
        release_hub_url,
        None,
        None,
    )
}

#[must_use]
pub fn build_bootstrap_plan_details_with_network(
    sel: &BootstrapMatrixSelection,
    resource_group: &str,
    resource_group_mode: &str,
    subscription_name: Option<&str>,
    release_hub_url: &str,
    vnet_name: Option<&str>,
    vnet_cidr: Option<&str>,
) -> Vec<String> {
    let runtime_flag = if sel.runtime_platform == "container-apps" {
        "aca"
    } else {
        "aks"
    };
    let db_flag = if sel.database_placement == "postgres-flex" {
        "managed"
    } else {
        "self-hosted"
    };
    let rg_mode_note = if resource_group_mode == "custom" {
        "custom name; created automatically if absent"
    } else {
        "auto-created if absent"
    };
    let vnet_name_clean = vnet_name.map(str::trim).filter(|s| !s.is_empty());
    let vnet_cidr_clean = vnet_cidr.map(str::trim).filter(|s| !s.is_empty());
    let vnet_summary = format!(
        "Network (VNet): {} · {}",
        vnet_name_clean.unwrap_or("auto-generated"),
        vnet_cidr_clean.unwrap_or("auto-select free /24")
    );
    let db_summary = match sel.database_placement.as_str() {
        "postgres-flex" => format!(
            "Database: Managed Azure PostgreSQL Flexible Server (PG 16, SSL, co-located in {})",
            sel.region
        ),
        "postgres-aks" => format!(
            "Database: Self-hosted AKS StatefulSet (deploy_rs/k8s-postgres-statefulset.yaml, 32 GiB managed-csi-premium PVC, same region {})",
            sel.region
        ),
        "postgres-aca" => format!(
            "Database: Self-hosted ACA internal TCP container ca-fdai-postgres:5432 (pgvector/pgvector:pg16, same region {})",
            sel.region
        ),
        _ => String::from("Database: PostgreSQL Flexible Server"),
    };
    let mut cli = format!(
        "Equivalent CLI: scripts/deployment/azure/deploy-console-azure.sh --runtime {runtime_flag} --database {db_flag} --region {} --resource-group {resource_group}",
        sel.region
    );
    if let Some(vn) = vnet_name_clean {
        cli.push_str(&format!(" --vnet-name {vn}"));
    }
    if let Some(vc) = vnet_cidr_clean {
        cli.push_str(&format!(" --vnet-cidr {vc}"));
    }
    let mut lines = Vec::with_capacity(8);
    if let Some(sub_name) = subscription_name.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(format!("Subscription: {sub_name}"));
    }
    lines.push(format!("Resource group: {resource_group} ({rg_mode_note})"));
    lines.push(vnet_summary);
    lines.push(format!(
        "Runtime: {} (same-region co-located in {})",
        sel.runtime_platform, sel.region
    ));
    lines.push(db_summary);
    lines.push(format!("Deployment mode: {}", sel.deployment_mode));
    lines.push(format!("Artifact origin: global Release Hub ({release_hub_url})"));
    lines.push(cli);
    lines
}
