// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Network isolation & Private Endpoint payload parsing and decision extraction
//! for Lifecycle Hub `/setup` (`hub_bootstrap`).

use super::*;

/// A new installation has no public ingress unless the operator chooses it. Retained plans without
/// a mode are older and stay `public`.
pub(super) const DEFAULT_NETWORK_ACCESS_MODE: &str = "private-backends";

pub(super) struct NetworkDefaults {
    pub network_access_mode: String,
    pub private_dns_mode: String,
    pub private_dns_resource_group: Option<String>,
    pub console_allowed_cidrs: Option<String>,
    pub egress: EgressProfile,
}

pub(super) fn load_network_defaults_from_env() -> NetworkDefaults {
    NetworkDefaults {
        network_access_mode: std::env::var("FDAI_BOOTSTRAP_NETWORK_MODE")
            .ok()
            .and_then(|s| validate_network_access_mode(&s).ok())
            .unwrap_or_else(|| String::from(DEFAULT_NETWORK_ACCESS_MODE)),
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
        egress: EgressProfile::from_env(),
    }
}

#[cfg(test)]
impl BootstrapDefaults {
    /// For tests that plan without a network choice. The real default needs an outbound path.
    pub(crate) fn public_network() -> Self {
        Self { network_access_mode: String::from("public"), ..Self::from_env() }
    }
}

pub(super) fn apply_network_target_fields(
    guard: &mut BootstrapSessionState,
    payload: &Map<String, Value>,
    runtime_platform: &str,
) -> Result<(), &'static str> {
    if let Some(raw_net) = payload.get("network_access_mode") {
        guard.network_access_mode = if raw_net.is_null() {
            String::from(DEFAULT_NETWORK_ACCESS_MODE)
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
    if let Some(egress) = EgressProfile::from_payload(payload)? {
        guard.egress = egress;
    }
    if guard.network_access_mode == "public" {
        guard.egress = EgressProfile::default();
    }
    // Allowed CIDRs filter public ingress. A new private installation has none.
    if !guard.egress.accepts_allowed_cidrs(&guard.network_access_mode) {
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
    pub egress: EgressProfile,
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
    let egress = EgressProfile::from_review_target(target, &guard.egress);
    DecisionNetworkFields {
        private_dns_mode: field("private_dns_mode")
            .unwrap_or_else(|| guard.private_dns_mode.clone()),
        private_dns_resource_group: nullable_field(
            "private_dns_resource_group",
            &guard.private_dns_resource_group,
        ),
        console_allowed_cidrs: if egress.accepts_allowed_cidrs(&network_access_mode) {
            nullable_field("console_allowed_cidrs", &guard.console_allowed_cidrs)
        } else {
            None
        },
        network_access_mode,
        egress,
    }
}

/// Parses an IPv6 address (with optional `/0..=128` CIDR prefix) starting at `start` in `input`.
/// Returns `(end_idx, addr_str, optional_cidr_suffix)`.
pub(super) fn parse_ipv6_token(input: &str, start: usize) -> Option<(usize, &str, Option<&str>)> {
    let bytes = input.as_bytes();
    let mut pos = start;
    let mut colon_count = 0usize;
    while pos < bytes.len()
        && (bytes[pos].is_ascii_hexdigit() || matches!(bytes[pos], b':' | b'.'))
    {
        if bytes[pos] == b':' {
            colon_count += 1;
        }
        pos += 1;
    }
    if colon_count < 2 || pos <= start {
        return None;
    }
    let mut end = pos;
    while end > start && bytes[end - 1] == b'.' {
        end -= 1;
    }
    // Strip trailing `:` unless it is `::`
    while end > start && bytes[end - 1] == b':' && (end < start + 2 || bytes[end - 2] != b':') {
        end -= 1;
    }
    let addr_str = &input[start..end];
    addr_str.parse::<std::net::Ipv6Addr>().ok()?;
    let mut final_end = end;
    let mut cidr_suffix = None;
    if final_end < bytes.len() && bytes[final_end] == b'/' {
        let slash = final_end;
        let mut p = slash + 1;
        while p < bytes.len() && bytes[p].is_ascii_digit() && p - (slash + 1) < 3 {
            p += 1;
        }
        if let Ok(mask_len) = input[slash + 1..p].parse::<u8>() {
            if mask_len <= 128 {
                cidr_suffix = Some(&input[slash..p]);
                final_end = p;
            }
        }
    }
    Some((final_end, addr_str, cidr_suffix))
}

fn is_high_signal_exec_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("error")
        || lower.contains("fail")
        || lower.contains("warn")
        || lower.contains("denied")
        || lower.contains("forbidden")
        || lower.contains("unauthorized")
        || lower.contains("quota")
        || lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("handoff")
        || lower.contains("ready")
        || lower.contains("exit")
        || lower.contains("exception")
        || lower.contains("http ")
        || lower.contains("===")
        || lower.starts_with('[')
}

pub(crate) fn extract_compact_exec_excerpt(
    raw_log: &str,
    max_lines: usize,
    max_bytes: usize,
) -> (Vec<String>, usize, bool) {
    use std::collections::HashSet;

    let cleaned = crate::hub_bootstrap_exec::normalize_terminal_output(raw_log);
    let mut collapsed: Vec<String> = Vec::new();
    let mut prev_norm: Option<String> = None;
    let mut repeat_count: usize = 0;

    for raw_line in cleaned.lines() {
        let line = raw_line.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        let norm = line.trim().to_string();
        if prev_norm.as_deref() == Some(norm.as_str()) {
            repeat_count += 1;
            continue;
        }
        if repeat_count > 0 {
            collapsed.push(format!("... (repeated {repeat_count}x)"));
            repeat_count = 0;
        }
        collapsed.push(line.to_string());
        prev_norm = Some(norm);
    }
    if repeat_count > 0 {
        collapsed.push(format!("... (repeated {repeat_count}x)"));
    }

    let total_lines = collapsed.len();
    if total_lines == 0 {
        return (Vec::new(), 0, false);
    }

    let mut selected_indices: Vec<usize> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    let tail_keep = max_lines.min(35);
    let tail_start = total_lines.saturating_sub(tail_keep);

    if total_lines <= max_lines {
        selected_indices.extend(0..total_lines);
    } else {
        let signal_budget = max_lines.saturating_sub(tail_keep);
        for (idx, line) in collapsed.iter().enumerate().take(tail_start) {
            if selected_indices.len() >= signal_budget {
                break;
            }
            if is_high_signal_exec_line(line) && seen.insert(idx) {
                selected_indices.push(idx);
            }
        }
        for idx in tail_start..total_lines {
            if seen.insert(idx) {
                selected_indices.push(idx);
            }
        }
        selected_indices.sort_unstable();
    }

    let mut result: Vec<String> = Vec::new();
    let mut omitted_earlier = false;
    let mut prev_idx: Option<usize> = None;
    let mut bytes_used = 0usize;
    let mut truncated = total_lines > selected_indices.len();

    for idx in selected_indices {
        if let Some(prev) = prev_idx {
            if idx > prev + 1 {
                let skipped = idx - prev - 1;
                let marker = format!("... ({skipped} lines omitted)");
                if bytes_used + marker.len() < max_bytes {
                    bytes_used += marker.len() + 1;
                    result.push(marker);
                }
                omitted_earlier = true;
            }
        } else if idx > 0 {
            let marker = format!("... ({idx} earlier lines omitted)");
            if bytes_used + marker.len() < max_bytes {
                bytes_used += marker.len() + 1;
                result.push(marker);
            }
            omitted_earlier = true;
        }
        let mut line = collapsed[idx].clone();
        let line_cap = if is_high_signal_exec_line(&line) { 1200 } else { 400 };
        if line.len() > line_cap {
            let mut cut = line_cap;
            while cut > 0 && !line.is_char_boundary(cut) {
                cut -= 1;
            }
            line.truncate(cut);
            line.push_str("...[truncated]");
        }
        if bytes_used + line.len() + 1 > max_bytes {
            truncated = true;
            break;
        }
        bytes_used += line.len() + 1;
        result.push(line);
        prev_idx = Some(idx);
    }
    if omitted_earlier {
        truncated = true;
    }
    (result, total_lines, truncated)
}

pub(super) fn validate_release_hub_url_strict(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err("invalid_release_hub_url");
    }
    let valid_chars = trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'-' | b'_' | b'[' | b']'));
    if !valid_chars || trimmed.contains("..") {
        return Err("invalid_release_hub_url");
    }
    let (is_http, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (false, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (true, r)
    } else {
        return Err("invalid_release_hub_url");
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err("invalid_release_hub_url");
    }
    let (host, port_opt) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close) = after_open.find(']') else {
            return Err("invalid_release_hub_url");
        };
        let ipv6_host = &after_open[..close];
        if ipv6_host.parse::<std::net::Ipv6Addr>().is_err() {
            return Err("invalid_release_hub_url");
        }
        let tail = &after_open[close + 1..];
        let port = if tail.is_empty() {
            None
        } else if let Some(p) = tail.strip_prefix(':') {
            Some(p)
        } else {
            return Err("invalid_release_hub_url");
        };
        (ipv6_host, port)
    } else if let Some((h, p)) = authority.split_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };
    if let Some(p) = port_opt {
        let parsed = p.parse::<u16>().map_err(|_| "invalid_release_hub_url")?;
        if parsed == 0 {
            return Err("invalid_release_hub_url");
        }
    }
    if host.is_empty()
        || host.starts_with(['.', '-'])
        || host.ends_with(['.', '-'])
        || host.contains('_')
    {
        return Err("invalid_release_hub_url");
    }
    if is_http {
        if is_loopback_host(authority) || is_loopback_host(host) {
            return Ok(trimmed.to_string());
        }
        return Err("non_loopback_release_hub_must_use_https");
    }
    Ok(trimmed.to_string())
}

pub(super) fn build_rollback_plan_json(guard: &BootstrapSessionState) -> Value {
    let effective_sub_id = guard.target_subscription().0;
    let (mut effective_rg, _, _) = guard.effective_resource_group_for(
        &guard.runtime_platform,
        &guard.region,
        effective_sub_id.as_deref(),
    );
    let sel = BootstrapMatrixSelection {
        runtime_platform: guard.runtime_platform.clone(),
        database_placement: guard.database_placement.clone(),
        deployment_mode: guard.deployment_mode.clone(),
        region: guard.region.clone(),
    };
    let planned = guard.planned_resources(&sel, effective_sub_id.as_deref());
    if guard.naming.is_custom_active() {
        if let Some(rg_row) = planned.iter().find(|r| r.key == "resource_group") {
            effective_rg = rg_row.name.clone();
        }
    }
    let ca_console = planned
        .iter()
        .find(|r| r.key == "ca_console")
        .map(|r| r.name.as_str());
    let mut plan = build_rollback_plan_payload_with_target_and_app(
        &guard.runtime_platform,
        &guard.database_placement,
        &guard.region,
        &guard.edition,
        Some(&effective_rg),
        ca_console,
    );
    // Without this the commands would act on the default subscription of the operator's Azure CLI.
    if let (Some(sub), Some(steps)) = (effective_sub_id, plan["steps"].as_array_mut()) {
        for step in steps {
            let Some(command) = step["command"].as_str().filter(|c| c.starts_with("az ")) else { continue };
            step["command"] = Value::String(format!("{command} --subscription {sub}"));
        }
    }
    plan
}

pub(super) fn build_rp_preflight_checks(
    probe: &AzurePermissionsProbe,
    sub_placeholder: &str,
) -> (Value, Value) {
    let rp_unknown = probe.policy_and_providers == "unknown";
    let mut rp_check = json!({
        "id": "azure-resource-providers",
        "label": "Required Azure Resource Providers",
        "label_ko": "필수 Azure 리소스 공급자(RP) 등록 상태",
        "status": if probe.policy_and_providers == "verified" { "pass" } else { "warn" },
        "detail": if rp_unknown {
            String::from("Could not query Azure Resource Provider status (CLI timeout or transient error). Refresh preflight or verify during deployment.")
        } else if probe.missing_providers.is_empty() {
            format!("{}/{} core Azure Resource Providers registered", probe.registered_providers, probe.total_providers)
        } else {
            format!(
                "{}/{} registered · missing: {}",
                probe.registered_providers,
                probe.total_providers,
                probe.missing_providers.join(", ")
            )
        },
        "detail_ko": if rp_unknown {
            String::from("Azure 리소스 공급자(RP) 등록 상태를 실시간으로 조회하지 못했습니다(시간 초과 또는 일시적 오류). 새로고침하거나 배포 단계에서 다시 확인합니다.")
        } else if probe.missing_providers.is_empty() {
            format!("필수 Azure 리소스 공급자 {}/{}개 등록 완료", probe.registered_providers, probe.total_providers)
        } else {
            format!(
                "{}/{}개 등록됨 · 미등록: {}",
                probe.registered_providers,
                probe.total_providers,
                probe.missing_providers.join(", ")
            )
        },
    });
    if !rp_unknown && !probe.missing_providers.is_empty() {
        let mut lines = vec![
            String::from("# Run as Azure Subscription Contributor or Owner (subscription scope):"),
            format!("az account set --subscription \"{sub_placeholder}\""),
        ];
        for ns in &probe.missing_providers {
            lines.push(format!(
                "az provider register --namespace \"{ns}\" --subscription \"{sub_placeholder}\" --wait"
            ));
        }
        rp_check["action_commands"] = Value::String(lines.join("\n"));
        rp_check["can_auto_fix"] = Value::Bool(probe.can_register_providers);
    }

    let mut rt_rp_check = json!({
        "id": "azure-runtime-discovery-providers",
        "label": "Runtime Discovery Resource Providers (7 domains)",
        "label_ko": "런타임 리소스 탐지용 Azure RP 등록 상태 (7개)",
        "status": if !rp_unknown && probe.runtime_discovery_missing_providers.is_empty() { "pass" } else { "warn" },
        "detail": if rp_unknown {
            String::from("Could not query runtime discovery Resource Provider status (CLI timeout or transient error).")
        } else if probe.runtime_discovery_missing_providers.is_empty() {
            format!(
                "{}/{} runtime discovery Resource Providers registered",
                probe.runtime_discovery_registered_providers,
                probe.runtime_discovery_total_providers
            )
        } else {
            format!(
                "{}/{} registered · missing for full observation: {}",
                probe.runtime_discovery_registered_providers,
                probe.runtime_discovery_total_providers,
                probe.runtime_discovery_missing_providers.join(", ")
            )
        },
        "detail_ko": if rp_unknown {
            String::from("런타임 탐지용 Azure RP 등록 상태를 실시간으로 조회하지 못했습니다(시간 초과 또는 일시적 오류).")
        } else if probe.runtime_discovery_missing_providers.is_empty() {
            format!(
                "런타임 탐지용 Azure RP {}/{}개 등록 완료",
                probe.runtime_discovery_registered_providers,
                probe.runtime_discovery_total_providers
            )
        } else {
            format!(
                "{}/{}개 등록됨 · 전체 탐지용 미등록 RP: {}",
                probe.runtime_discovery_registered_providers,
                probe.runtime_discovery_total_providers,
                probe.runtime_discovery_missing_providers.join(", ")
            )
        },
    });
    if !rp_unknown && !probe.runtime_discovery_missing_providers.is_empty() {
        let mut lines = vec![
            String::from("# Run as Azure Subscription Contributor or Owner (enables full ARG/Policy/Defender/Cost/Monitor discovery):"),
            format!("az account set --subscription \"{sub_placeholder}\""),
        ];
        for ns in &probe.runtime_discovery_missing_providers {
            lines.push(format!(
                "az provider register --namespace \"{ns}\" --subscription \"{sub_placeholder}\""
            ));
        }
        rt_rp_check["action_commands"] = Value::String(lines.join("\n"));
        rt_rp_check["can_auto_fix"] = Value::Bool(probe.can_register_providers);
    }

    (rp_check, rt_rp_check)
}
