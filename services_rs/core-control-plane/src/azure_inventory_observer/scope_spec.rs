// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified `AuthorizedScopeSpec` (Subscription + optional Resource Group allowlist) and
//! KQL/ARM scope filtering helpers shared across all Azure runtime collectors.
//!
//! Ensures that when an enterprise customer onboards specific Resource Groups
//! (`mode: "resourceGroups"` in `settings:onboarding:azure-scope:v1`), inventory, activity log,
//! resource health, cost, and recovery collectors all respect the exact same RG boundary.
#![deny(clippy::all)]

use fdai_http_runtime::serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// One authorized Azure observation scope: either an entire subscription (`resource_groups: None`)
/// or an explicit list of Resource Groups inside that subscription (`resource_groups: Some(rgs)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizedScopeSpec {
    pub subscription_id: String,
    pub resource_groups: Option<Vec<String>>,
}

/// Validates a safe Azure Resource Group name (no quotes, slashes, whitespace, or KQL metachars).
#[must_use]
pub fn is_valid_rg_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 90
        && trimmed.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'(' | b')')
        })
}

/// Parses `settings:onboarding:azure-scope:v1` JSON into full `AuthorizedScopeSpec` entries,
/// preserving both `mode: "all"` and `mode: "resourceGroups"` with their validated RG lists.
#[must_use]
pub fn parse_saved_azure_scope_specs(raw: &str) -> Vec<AuthorizedScopeSpec> {
    let Ok(val) = fdai_http_runtime::serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    if val
        .get("disconnected")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Vec::new();
    }
    let Some(scopes) = val.get("scopes").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen_subs = BTreeSet::new();
    for entry in scopes {
        let Some(sub) = entry
            .get("subscriptionId")
            .or_else(|| entry.get("subscription_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 128
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            })
        else {
            continue;
        };
        if !seen_subs.insert(sub.to_ascii_lowercase()) {
            continue;
        }
        let mode = entry
            .get("mode")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("all");
        let is_rg_mode = mode.eq_ignore_ascii_case("resourceGroups")
            || mode.eq_ignore_ascii_case("resource_groups");
        let resource_groups = if is_rg_mode {
            let mut rgs = Vec::new();
            let mut seen_rgs = BTreeSet::new();
            let arr = entry
                .get("resourceGroups")
                .or_else(|| entry.get("resource_groups"))
                .and_then(Value::as_array);
            if let Some(items) = arr {
                for item in items {
                    if let Some(rg) = item.as_str().map(str::trim).filter(|s| is_valid_rg_name(s)) {
                        if seen_rgs.insert(rg.to_ascii_lowercase()) {
                            rgs.push(rg.to_string());
                            if rgs.len() >= 200 {
                                break;
                            }
                        }
                    }
                }
            }
            if rgs.is_empty() {
                None
            } else {
                Some(rgs)
            }
        } else {
            None
        };
        out.push(AuthorizedScopeSpec {
            subscription_id: sub.to_string(),
            resource_groups,
        });
        if out.len() >= 64 {
            break;
        }
    }
    if crate::observed_subscriptions::is_auto_include(&val) {
        append_automatic(&mut out, crate::observed_subscriptions::automatic());
    }
    out
}

/// Adds whole subscriptions that were found automatically; an existing entry keeps its own limit.
fn append_automatic(specs: &mut Vec<AuthorizedScopeSpec>, automatic: Vec<String>) {
    for subscription_id in automatic {
        if specs.len() >= crate::observed_subscriptions::MAX_OBSERVED {
            break;
        }
        if !specs.iter().any(|s| s.subscription_id.eq_ignore_ascii_case(&subscription_id)) {
            specs.push(AuthorizedScopeSpec { subscription_id, resource_groups: None });
        }
    }
}

/// Builds a map of lowercase `subscription_id -> Vec<rg_name>` for RG-scoped subscriptions only.
#[must_use]
pub fn rg_allowlist_map(specs: &[AuthorizedScopeSpec]) -> BTreeMap<String, Vec<String>> {
    let mut map = BTreeMap::new();
    for spec in specs {
        if let Some(rgs) = &spec.resource_groups {
            if !rgs.is_empty() {
                map.insert(spec.subscription_id.to_ascii_lowercase(), rgs.clone());
            }
        }
    }
    map
}

fn format_kql_rg_list(rgs: &[String]) -> String {
    rgs.iter()
        .filter(|rg| is_valid_rg_name(rg))
        .map(|rg| format!("'{rg}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Appends a strict subscription+resourceGroup filter to an ARG `Resources` or `AuthorizationResources`
/// query when any authorized scope is RG-scoped. Returns `base_kql` untouched when all scopes are whole-subscription.
#[must_use]
pub fn apply_rg_filter_to_arg_kql(base_kql: &str, specs: &[AuthorizedScopeSpec]) -> String {
    if !specs.iter().any(|s| s.resource_groups.is_some()) {
        return base_kql.to_string();
    }
    let mut clauses = Vec::new();
    for spec in specs {
        let sub = spec.subscription_id.trim();
        if sub.is_empty()
            || !sub
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            continue;
        }
        match &spec.resource_groups {
            Some(rgs) if !rgs.is_empty() => {
                let list = format_kql_rg_list(rgs);
                if !list.is_empty() {
                    clauses.push(format!(
                        "(subscriptionId =~ '{sub}' and resourceGroup in~ ({list}))"
                    ));
                }
            }
            _ => {
                clauses.push(format!("(subscriptionId =~ '{sub}')"));
            }
        }
    }
    if clauses.is_empty() {
        return base_kql.to_string();
    }
    format!("{base_kql}\n| where {}", clauses.join(" or "))
}

/// Appends an RG filter to `ResourceContainers` queries (keeping subscription rows while restricting
/// `microsoft.resources/subscriptions/resourcegroups` rows to authorized RGs).
#[must_use]
pub fn apply_rg_filter_to_containers_kql(base_kql: &str, specs: &[AuthorizedScopeSpec]) -> String {
    if !specs.iter().any(|s| s.resource_groups.is_some()) {
        return base_kql.to_string();
    }
    let mut clauses = Vec::new();
    for spec in specs {
        let sub = spec.subscription_id.trim();
        if sub.is_empty()
            || !sub
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            continue;
        }
        match &spec.resource_groups {
            Some(rgs) if !rgs.is_empty() => {
                let list = format_kql_rg_list(rgs);
                if !list.is_empty() {
                    clauses.push(format!(
                        "(subscriptionId =~ '{sub}' and (type =~ 'microsoft.resources/subscriptions' or name in~ ({list}) or resourceGroup in~ ({list})))"
                    ));
                }
            }
            _ => {
                clauses.push(format!("(subscriptionId =~ '{sub}')"));
            }
        }
    }
    if clauses.is_empty() {
        return base_kql.to_string();
    }
    format!("{base_kql}\n| where {}", clauses.join(" or "))
}

/// Filters ARM/ARG rows so RG-scoped subscriptions never ingest resources outside their authorized RGs.
#[must_use]
pub fn filter_rows_by_scope_specs(
    rows: Vec<Value>,
    specs: &[AuthorizedScopeSpec],
) -> Vec<Value> {
    let allow_map = rg_allowlist_map(specs);
    if allow_map.is_empty() {
        return rows;
    }
    rows.into_iter()
        .filter(|row| {
            let id = row.get("id").and_then(Value::as_str).unwrap_or("");
            let sub = super::extract_subscription_from_arm_id(id)
                .to_ascii_lowercase();
            let sub_key = if sub.is_empty() {
                row.get("subscriptionId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
            } else {
                sub
            };
            let Some(allowed_rgs) = allow_map.get(&sub_key) else {
                return true;
            };
            let row_type = row
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if row_type.eq_ignore_ascii_case("microsoft.resources/subscriptions") {
                return true;
            }
            let rg = super::extract_resource_group_from_arm_id(id);
            let eff_rg = if rg.is_empty() {
                row.get("resourceGroup")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        if row_type.eq_ignore_ascii_case(
                            "microsoft.resources/subscriptions/resourcegroups",
                        ) {
                            row.get("name").and_then(Value::as_str)
                        } else {
                            None
                        }
                    })
                    .unwrap_or("")
                    .trim()
            } else {
                rg.as_str()
            };
            if eff_rg.is_empty() {
                return false;
            }
            allowed_rgs.iter().any(|a| a.eq_ignore_ascii_case(eff_rg))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn parses_all_and_resource_group_modes_and_rejects_bad_rg_names() {
        let raw = json!({
            "disconnected": false,
            "scopes": [
                {
                    "subscriptionId": "00000000-0000-0000-0000-000000000001",
                    "mode": "resourceGroups",
                    "resourceGroups": ["rg-app", "rg-data", "bad'rg;drop", "RG-APP"]
                },
                {
                    "subscriptionId": "00000000-0000-0000-0000-000000000002",
                    "mode": "all",
                    "resourceGroups": []
                }
            ]
        })
        .to_string();

        let specs = parse_saved_azure_scope_specs(&raw);
        assert_eq!(specs.len(), 2);
        assert_eq!(
            specs[0].resource_groups.as_deref(),
            Some(&[String::from("rg-app"), String::from("rg-data")][..])
        );
        assert_eq!(specs[1].resource_groups, None);

        let kql = apply_rg_filter_to_arg_kql("Resources | project id", &specs);
        assert!(kql.contains("resourceGroup in~ ('rg-app', 'rg-data')"));
        assert!(kql.contains("(subscriptionId =~ '00000000-0000-0000-0000-000000000002')"));
        assert!(!kql.contains("drop"));
    }

    #[test]
    fn automatic_subscriptions_are_added_once_and_keep_existing_limits() {
        const LIMITED: &str = "00000000-0000-0000-0000-00000000000a";
        const NEW: &str = "00000000-0000-0000-0000-00000000000b";
        let mut specs = vec![AuthorizedScopeSpec {
            subscription_id: LIMITED.to_string(),
            resource_groups: Some(vec![String::from("rg-app")]),
        }];
        append_automatic(&mut specs, vec![LIMITED.to_uppercase(), NEW.to_string(), NEW.to_string()]);
        assert_eq!(specs.len(), 2);
        assert!(specs[0].resource_groups.is_some());
        assert_eq!((specs[1].subscription_id.as_str(), &specs[1].resource_groups), (NEW, &None));
    }

    #[test]
    fn filter_rows_keeps_only_authorized_rgs_for_rg_scoped_subscription() {
        let specs = vec![AuthorizedScopeSpec {
            subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            resource_groups: Some(vec![String::from("rg-allowed")]),
        }];
        let rows = vec![
            json!({
                "id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-allowed/providers/Microsoft.Compute/virtualMachines/vm-1",
                "type": "Microsoft.Compute/virtualMachines"
            }),
            json!({
                "id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-denied/providers/Microsoft.Compute/virtualMachines/vm-2",
                "type": "Microsoft.Compute/virtualMachines"
            }),
            json!({
                "id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-allowed",
                "name": "rg-allowed",
                "type": "Microsoft.Resources/subscriptions/resourceGroups"
            }),
        ];
        let filtered = filter_rows_by_scope_specs(rows, &specs);
        assert_eq!(filtered.len(), 2);
        assert!(filtered
            .iter()
            .all(|r| r["id"].as_str().is_some_and(|s| s.contains("rg-allowed"))));
    }
}
