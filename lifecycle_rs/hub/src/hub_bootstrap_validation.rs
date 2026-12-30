// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Input validation and plan-detail builders for Lifecycle Hub `/setup` bootstrap.

use crate::hub_bootstrap::BootstrapMatrixSelection;
use crate::hub_bootstrap_egress::EgressProfile;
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
    let (ver_no_build, build_meta) = match t.find('+') {
        Some(idx) => (&t[..idx], Some(&t[idx + 1..])),
        None => (t, None),
    };
    let (core, prerelease) = match ver_no_build.find('-') {
        Some(idx) => (&ver_no_build[..idx], Some(&ver_no_build[idx + 1..])),
        None => (ver_no_build, None),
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
    let valid_dot_idents = |s: &str| {
        !s.is_empty()
            && s.split('.').all(|seg| {
                !seg.is_empty()
                    && seg
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    };
    if let Some(pre) = prerelease {
        if !valid_dot_idents(pre) {
            return Err("invalid_release_version");
        }
    }
    if let Some(build) = build_meta {
        if !valid_dot_idents(build) {
            return Err("invalid_release_version");
        }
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

/// Validate network isolation / Private Endpoint mode.
/// Empty defaults to `"public"` for backward compatibility.
pub fn validate_network_access_mode(raw: &str) -> Result<String, &'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "public" => Ok(String::from("public")),
        "private-backends" | "private_backends" | "private" => {
            Ok(String::from("private-backends"))
        }
        "full-private" | "full_private" | "closed" => Ok(String::from("full-private")),
        _ => Err("invalid_network_access_mode"),
    }
}

/// Validate Private DNS Zone provisioning mode (`auto` or `existing`).
pub fn validate_private_dns_mode(raw: &str) -> Result<String, &'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Ok(String::from("auto")),
        "existing" => Ok(String::from("existing")),
        _ => Err("invalid_private_dns_mode"),
    }
}

/// Validate an optional comma-separated list of IPv4 CIDRs (up to 16 entries)
/// for optional Console HTTPS ingress IP restrictions.
pub fn validate_optional_cidr_list(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let mut normalized = Vec::new();
    for item in trimmed.split(',') {
        let entry = item.trim();
        if entry.is_empty() {
            continue;
        }
        if normalized.len() >= 16 {
            return Err("invalid_console_allowed_cidrs");
        }
        let (addr, len_str) = entry
            .split_once('/')
            .ok_or("invalid_console_allowed_cidrs")?;
        let ip: std::net::Ipv4Addr = addr.parse().map_err(|_| "invalid_console_allowed_cidrs")?;
        let len: u32 = len_str
            .parse()
            .map_err(|_| "invalid_console_allowed_cidrs")?;
        if len == 0 || len > 32 {
            return Err("invalid_console_allowed_cidrs");
        }
        let host_mask = if len == 32 {
            0
        } else {
            u32::MAX >> len
        };
        if (u32::from(ip) & host_mask) != 0 {
            return Err("invalid_console_allowed_cidrs");
        }
        // Only an existing private-backends installation has external HTTPS ingress, which sees public
        // client IPs. Reject non-routable private/loopback/link-local/CGNAT CIDRs so operators
        // cannot accidentally lock themselves out with a VNet CIDR or Jumpbox private IP.
        let oct = ip.octets();
        let is_non_public = oct[0] == 0
            || oct[0] == 10
            || oct[0] == 127
            || (oct[0] == 100 && (64..=127).contains(&oct[1]))
            || (oct[0] == 169 && oct[1] == 254)
            || (oct[0] == 172 && (16..=31).contains(&oct[1]))
            || (oct[0] == 192 && oct[1] == 168)
            || oct[0] >= 224;
        if is_non_public {
            return Err("invalid_console_allowed_cidrs_private_ip");
        }
        let canonical = format!("{ip}/{len}");
        if !normalized.contains(&canonical) {
            normalized.push(canonical);
        }
    }
    if normalized.is_empty() {
        return Err("invalid_console_allowed_cidrs");
    }
    Ok(normalized.join(","))
}

/// Enforce minimum VNet CIDR size when splitting subnets for Private Endpoints.
/// AKS private mode requires at least `/24` to carve AKS node subnet (`/25`) + PE subnet (`/26`).
pub fn validate_vnet_cidr_for_network_mode(
    cidr: Option<&str>,
    runtime_platform: &str,
    network_access_mode: &str,
) -> Result<(), &'static str> {
    if network_access_mode == "public" {
        return Ok(());
    }
    let Some(raw) = cidr.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let clean = validate_vnet_cidr(raw)?;
    let prefix: u32 = clean
        .split_once('/')
        .and_then(|(_, p)| p.parse().ok())
        .ok_or("invalid_vnet_cidr")?;
    if runtime_platform == "aks" && prefix > 24 {
        return Err("aks_private_vnet_cidr_too_small");
    }
    Ok(())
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
/// Must be a canonical private IPv4 network between /16 and /25, outside 172.30.0.0/16 and
/// 172.31.0.0/16, which Azure Container Apps and AKS reserve.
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
    if o[0] == 172 && o[1] >= 30 {
        return Err("reserved_vnet_cidr");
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
    build_bootstrap_plan_details_with_network_profile(
        sel,
        resource_group,
        resource_group_mode,
        subscription_name,
        release_hub_url,
        vnet_name,
        vnet_cidr,
        "public",
        "auto",
        None,
        None,
        &EgressProfile::default(),
    )
}

#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn build_bootstrap_plan_details_with_network_profile(
    sel: &BootstrapMatrixSelection,
    resource_group: &str,
    resource_group_mode: &str,
    subscription_name: Option<&str>,
    release_hub_url: &str,
    vnet_name: Option<&str>,
    vnet_cidr: Option<&str>,
    network_access_mode: &str,
    private_dns_mode: &str,
    private_dns_rg: Option<&str>,
    console_allowed_cidrs: Option<&str>,
    egress: &EgressProfile,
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
    let net_mode = match network_access_mode.trim() {
        "private-backends" => "private-backends",
        "full-private" => "full-private",
        _ => "public",
    };
    let dns_mode = if private_dns_mode.trim() == "existing" {
        "existing"
    } else {
        "auto"
    };
    let dns_rg_clean = private_dns_rg.map(str::trim).filter(|s| !s.is_empty());
    let cidrs_clean = console_allowed_cidrs
        .map(str::trim)
        .filter(|s| !s.is_empty() && egress.accepts_allowed_cidrs(net_mode));
    let vnet_name_clean = vnet_name.map(str::trim).filter(|s| !s.is_empty());
    let vnet_cidr_clean = vnet_cidr.map(str::trim).filter(|s| !s.is_empty());
    let vnet_summary = format!(
        "Network (VNet): {} · {}",
        vnet_name_clean.unwrap_or("auto-generated"),
        vnet_cidr_clean.unwrap_or("auto-select free /24")
    );
    let isolation_summary = match net_mode {
        "private-backends" => {
            let db_pe = if sel.database_placement == "postgres-flex" {
                "PostgreSQL Flexible Server PE (VNet migration job, no public firewall)"
            } else {
                "Storage Files PE (publicNetworkAccess Disabled)"
            };
            let ingress_note = if egress.internal_ingress(net_mode) {
                "Console internal only + Entra sign-in; VPN or a connected network required"
            } else {
                "existing Console HTTPS ingress kept + Entra Easy Auth"
            };
            format!("Network isolation: private-backends (ACR Premium PE + {db_pe}; {ingress_note})")
        }
        "full-private" => {
            let ingress_note = if sel.runtime_platform == "container-apps" {
                "ACA internal-only environment + Private DNS"
            } else {
                "AKS private cluster + internal LoadBalancer/ClusterIP"
            };
            format!(
                "Network isolation: full-private (All backend Private Endpoints + {ingress_note}; VPN/Bastion/VNet access required)"
            )
        }
        _ => String::from("Network isolation: public (default compatibility profile)"),
    };
    let db_summary = match sel.database_placement.as_str() {
        "postgres-flex" => {
            if net_mode != "public" {
                format!(
                    "Database: Managed Azure PostgreSQL Flexible Server (PG 16, Private Endpoint, publicNetworkAccess Disabled, VNet migration job in {})",
                    sel.region
                )
            } else {
                format!(
                    "Database: Managed Azure PostgreSQL Flexible Server (PG 16, SSL, co-located in {})",
                    sel.region
                )
            }
        }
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
    let rg_cli = if resource_group
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        resource_group.to_string()
    } else {
        format!("\"{resource_group}\"")
    };
    let mut cli = format!(
        "Equivalent CLI: scripts/deployment/azure/deploy-console-azure.sh --runtime {runtime_flag} --database {db_flag} --region {} --resource-group {rg_cli}",
        sel.region
    );
    if let Some(vn) = vnet_name_clean {
        cli.push_str(&format!(" --vnet-name {vn}"));
    }
    if let Some(vc) = vnet_cidr_clean {
        cli.push_str(&format!(" --vnet-cidr {vc}"));
    }
    if net_mode != "public" {
        cli.push_str(&format!(" --network-mode {net_mode}"));
        if sel.database_placement == "postgres-flex" {
            cli.push_str(" --no-allow-azure-services");
        }
        if dns_mode == "existing" {
            cli.push_str(" --private-dns-mode existing");
            if let Some(drg) = dns_rg_clean {
                cli.push_str(&format!(" --private-dns-rg {drg}"));
            }
        }
        cli.push_str(&egress.cli_suffix(net_mode));
        if let Some(cidrs) = cidrs_clean {
            cli.push_str(&format!(" --console-allowed-cidrs {cidrs}"));
        }
    }
    let mut lines = Vec::with_capacity(11);
    if let Some(sub_name) = subscription_name.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(format!("Subscription: {sub_name}"));
    }
    lines.push(format!("Resource group: {resource_group} ({rg_mode_note})"));
    lines.push(vnet_summary);
    if net_mode != "public" {
        lines.push(isolation_summary);
        lines.extend(egress.plan_summary(net_mode));
        let dns_line = if dns_mode == "existing" {
            format!(
                "Private DNS: reuse existing Private DNS Zones in resource group {}",
                dns_rg_clean.unwrap_or("<required>")
            )
        } else {
            String::from("Private DNS: auto-create Private DNS Zones & VNet links in target resource group")
        };
        lines.push(dns_line);
        if let Some(cidrs) = cidrs_clean {
            lines.push(format!("Console ingress CIDR allowlist: {cidrs}"));
        }
    }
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

pub fn validate_install_target(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "" | "console" => Ok(String::from("console")),
        "lifecycle-hub" | "hub" | "always-on-hub" => Ok(String::from("lifecycle-hub")),
        _ => Err("invalid_install_target"),
    }
}

pub fn validate_optional_uuid(raw: &str, err: &'static str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let bytes = t.as_bytes();
    if bytes.len() != 36 {
        return Err(err);
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return Err(err);
            }
        } else if !b.is_ascii_hexdigit() {
            return Err(err);
        }
    }
    Ok(t.to_ascii_lowercase())
}

pub fn validate_optional_uuid_list(raw: &str, err: &'static str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let mut normalized = Vec::new();
    for part in t.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        normalized.push(validate_optional_uuid(p, err)?);
    }
    if normalized.len() > 20 {
        return Err(err);
    }
    Ok(normalized.join(","))
}

/// Validates an optional initial Console Owner identifier: either an Entra user
/// Object ID (UUID) or an email/UPN (`user@domain.tld`). Rejects whitespace,
/// quotes, and shell metacharacters.
pub fn validate_optional_console_owner(raw: &str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if let Ok(uuid) = validate_optional_uuid(t, "invalid_console_owner") {
        return Ok(uuid);
    }
    if t.len() <= 128 && !t.contains("..") {
        let mut parts = t.split('@');
        if let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) {
            let local_ok = !local.is_empty()
                && !local.starts_with('.')
                && !local.ends_with('.')
                && local.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-')
                });
            let domain_ok = domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !domain.starts_with('-')
                && !domain.ends_with('-')
                && domain
                    .rsplit('.')
                    .next()
                    .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()))
                && domain
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
            if local_ok && domain_ok {
                return Ok(t.to_string());
            }
        }
    }
    Err("invalid_console_owner")
}

pub fn validate_optional_hub_image(raw: &str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let ok = t.len() <= 256
        && t.as_bytes()[0].is_ascii_alphanumeric()
        && !t.contains("..")
        && t.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/' | b':' | b'@')
        });
    if ok {
        Ok(t.to_string())
    } else {
        Err("invalid_hub_image")
    }
}

pub fn validate_optional_hub_app_name(raw: &str) -> Result<String, &'static str> {
    let t = raw.trim().to_ascii_lowercase();
    if t.is_empty() {
        return Ok(String::new());
    }
    let bytes = t.as_bytes();
    let ok = (2..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-');
    if ok {
        Ok(t)
    } else {
        Err("invalid_hub_app_name")
    }
}

pub fn validate_optional_operator_scope(raw: &str) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let ok = t.len() <= 160
        && t.as_bytes()[0].is_ascii_alphanumeric()
        && !t.contains("..")
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'_' | b'-'));
    if ok {
        Ok(t.to_string())
    } else {
        Err("invalid_entra_operator_scope")
    }
}

#[must_use]
pub fn default_lifecycle_hub_resource_group(region: &str, subscription_id: Option<&str>) -> String {
    let rshort = crate::hub_bootstrap_naming::region_short_token(region);
    let sub_hash = subscription_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sha256_hex(s.as_bytes())[..6].to_string())
        .unwrap_or_else(|| String::from("000000"));
    format!("rg-fdai-hub-{rshort}-{sub_hash}")
}

#[must_use]
pub fn default_lifecycle_hub_app_name(region: &str, subscription_id: Option<&str>) -> String {
    let rshort = crate::hub_bootstrap_naming::region_short_token(region);
    let sub_hash = subscription_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sha256_hex(s.as_bytes())[..6].to_string())
        .unwrap_or_else(|| String::from("000000"));
    format!("ca-fdai-hub-{rshort}-{sub_hash}")
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_lifecycle_hub_plan_details(
    region: &str,
    database_placement: &str,
    resource_group: &str,
    resource_group_mode: &str,
    hub_app_name: &str,
    subscription_name: Option<&str>,
    release_hub_url: &str,
    hub_image: Option<&str>,
    entra_tenant_id: Option<&str>,
    entra_client_id: Option<&str>,
) -> Vec<String> {
    let db_flag = if database_placement == "postgres-flex" {
        "managed"
    } else {
        "embedded-files"
    };
    let db_summary = if db_flag == "managed" {
        format!("State storage: Managed Azure PostgreSQL Flexible Server (PG 16, SSL, same region {region})")
    } else {
        format!("State storage: Durable Azure Files mount (/state, single replica in {region})")
    };
    let rg_mode_note = if resource_group_mode == "custom" {
        "custom name; created automatically if absent"
    } else {
        "auto-created if absent"
    };
    let entra_summary = match (
        entra_tenant_id.map(str::trim).filter(|s| !s.is_empty()),
        entra_client_id.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(tid), Some(cid)) => {
            format!("Entra operator auth: inline binding (tenant {tid}, app {cid})")
        }
        _ => String::from(
            "Entra operator auth: Phase 2 handoff after deploy (fail-closed standby; zero Entra permissions needed for Phase 1)",
        ),
    };
    let mut cli = format!(
        "Equivalent CLI: scripts/deployment/azure/deploy-lifecycle-hub-azure.sh --region {region} --database {db_flag} --resource-group \"{resource_group}\" --hub-app-name {hub_app_name} --release-hub-url {release_hub_url}"
    );
    if let Some(img) = hub_image.map(str::trim).filter(|s| !s.is_empty()) {
        cli.push_str(&format!(" --hub-image {img}"));
    }
    if let (Some(tid), Some(cid)) = (
        entra_tenant_id.map(str::trim).filter(|s| !s.is_empty()),
        entra_client_id.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        cli.push_str(&format!(" --entra-tenant-id {tid} --entra-client-id {cid}"));
    }
    let mut lines = Vec::with_capacity(8);
    if let Some(sub_name) = subscription_name.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(format!("Subscription: {sub_name}"));
    }
    lines.push(String::from("Install target: Always-on FDAI Lifecycle Hub (Azure Container Apps)"));
    lines.push(format!("Resource group: {resource_group} ({rg_mode_note})"));
    lines.push(format!("Container App: {hub_app_name} (external HTTPS :8080 in {region})"));
    lines.push(db_summary);
    lines.push(entra_summary);
    lines.push(format!("Catalog upstream: {release_hub_url} (pull-only)"));
    lines.push(cli);
    lines
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_hub_entra_handoff_payload(
    hub_url: Option<&str>,
    resource_group: &str,
    hub_app_name: &str,
    entra_tenant_id: Option<&str>,
    entra_client_id: Option<&str>,
    entra_operator_scope: Option<&str>,
    entra_operator_ids: Option<&str>,
    entra_bound: bool,
) -> serde_json::Value {
    let effective_url = hub_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("https://<hub-fqdn>");
    let tid_placeholder = entra_tenant_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("<TENANT_ID>");
    let cid_placeholder = entra_client_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("<APP_CLIENT_ID>");
    let oid_placeholder = entra_operator_ids
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("<OPERATOR_OBJECT_ID>");
    let scope_display = entra_operator_scope
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("api://{cid_placeholder}/Hub.Operator"));

    let entra_admin_cli_snippet = format!(
        "APP_JSON=$(az ad app create --display-name \"fdai-lifecycle-hub\" --sign-in-audience AzureADMyOrg --query \"{{appId:appId, id:id}}\" -o json)\n\
         APP_ID=$(echo \"$APP_JSON\" | jq -r .appId)\n\
         APP_OBJ=$(echo \"$APP_JSON\" | jq -r .id)\n\
         az ad app update --id \"$APP_ID\" --identifier-uris \"api://${{APP_ID}}\"\n\
         az rest --method PATCH --url \"https://graph.microsoft.com/v1.0/applications/${{APP_OBJ}}\" --headers \"Content-Type=application/json\" --body \"{{\\\"spa\\\":{{\\\"redirectUris\\\":[\\\"{effective_url}\\\"]}}}}\"\n\
         echo \"ENTRA_CLIENT_ID=$APP_ID\""
    );
    let contributor_bind_cli_snippet = format!(
        "scripts/deployment/azure/deploy-lifecycle-hub-azure.sh --bind-entra-only --resource-group \"{resource_group}\" --hub-app-name \"{hub_app_name}\" --entra-tenant-id \"{tid_placeholder}\" --entra-client-id \"{cid_placeholder}\" --entra-operator-ids \"{oid_placeholder}\""
    );

    serde_json::json!({
        "hub_url": hub_url,
        "redirect_uri": effective_url,
        "resource_group": resource_group,
        "hub_app_name": hub_app_name,
        "required_scope": scope_display,
        "entra_bound": entra_bound,
        "entra_tenant_id": entra_tenant_id,
        "entra_client_id": entra_client_id,
        "entra_operator_scope": entra_operator_scope,
        "entra_operator_ids": entra_operator_ids,
        "entra_admin_cli_snippet": entra_admin_cli_snippet,
        "contributor_bind_cli_snippet": contributor_bind_cli_snippet
    })
}
