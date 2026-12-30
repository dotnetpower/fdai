// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust SRE Scenario Lab retained-resource adoption, store-demo readback,
//! and Terraform JSON diagnostic/plan-subset analyzer.
//! Replaces `scripts/deployment/scenario-lab/{adopt_retained_resources,readback_store_demo,terraform_diagnostics}.py`.
#![forbid(unsafe_code)]

use crate::ops::{canonical_json_string, https_json_request, is_sha40, utc_now_iso8601};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

// =========================================================================
// 1. scenario-lab-adopt-retained-resources
// =========================================================================

pub fn run_adopt_retained_resources_cli(args: &[String]) -> Result<String, String> {
    let get_arg = |flag: &str| -> Result<String, String> {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
            .ok_or_else(|| format!("{flag} is required"))
    };
    let state_path = PathBuf::from(get_arg("--state-addresses")?);
    let output_path = PathBuf::from(get_arg("--output")?);
    let mysql_zone_name = args
        .windows(2)
        .find(|w| w[0] == "--mysql-zone-name")
        .map(|w| w[1].clone())
        .unwrap_or_default();
    let gh_output = args
        .windows(2)
        .find(|w| w[0] == "--github-output")
        .map(|w| PathBuf::from(&w[1]));
    let subscription_id = get_arg("--subscription-id")?;
    let resource_group = get_arg("--resource-group")?;
    let region_short = get_arg("--region-short")?;
    let _runner_principal_id = get_arg("--runner-principal-id")?;

    let state_raw = fs::read_to_string(&state_path)
        .map_err(|_| String::from("the state address list is unreadable"))?;
    let existing: BTreeSet<&str> = state_raw.lines().map(str::trim).filter(|l| !l.is_empty()).collect();

    let candidates: Vec<(&str, String)> = vec![
        (
            "azurerm_resource_group.lab",
            format!("/subscriptions/{subscription_id}/resourceGroups/{resource_group}"),
        ),
        (
            "azurerm_private_dns_zone.mysql",
            if mysql_zone_name.is_empty() {
                String::new()
            } else {
                format!(
                    "/subscriptions/{subscription_id}/resourceGroups/{resource_group}/providers/Microsoft.Network/privateDnsZones/{mysql_zone_name}"
                )
            },
        ),
    ];

    let mut blocks = Vec::new();
    let mut summary_lines = Vec::new();
    for (addr, arm_id) in candidates {
        if existing.contains(addr) || arm_id.is_empty() {
            continue;
        }
        let check = Command::new("az")
            .args(["resource", "show", "--ids", &arm_id, "--only-show-errors", "-o", "none"])
            .output();
        if check.is_ok_and(|o| o.status.success()) {
            blocks.push(format!(
                "import {{\n  to = {addr}\n  id = \"{arm_id}\"\n}}\n"
            ));
            summary_lines.push(format!("adopt\t{addr}"));
        }
    }

    let rendered = if blocks.is_empty() {
        format!("# No retained scenario-lab resources required import ({region_short}).\n")
    } else {
        blocks.join("\n")
    };
    if let Some(p) = output_path.parent() {
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
        }
    }
    fs::write(&output_path, &rendered)
        .map_err(|e| format!("write {}: {e}", output_path.display()))?;
    if let Some(go) = gh_output {
        if let Ok(mut fh) = OpenOptions::new().create(true).append(true).open(&go) {
            let _ = writeln!(fh, "adopted_count={}", blocks.len());
        }
    }
    summary_lines.push(format!(
        "Scenario lab retained-resource adoption: {} import.",
        blocks.len()
    ));
    Ok(summary_lines.join("\n"))
}

// =========================================================================
// 2. scenario-lab-readback-store-demo
// =========================================================================

pub fn run_readback_store_demo_cli(args: &[String]) -> Result<String, String> {
    let get_arg = |flag: &str| -> Result<String, String> {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
            .ok_or_else(|| format!("{flag} is required"))
    };
    let output_path = PathBuf::from(get_arg("--output")?);
    let store_front_url = get_arg("--store-front-url")?;
    let resource_group = get_arg("--resource-group")?;
    let cluster_name = get_arg("--cluster-name")?;
    let source_commit = get_arg("--source-commit")?;
    let run_id = get_arg("--run-id")?;
    let run_attempt = get_arg("--run-attempt")?;

    if !store_front_url.starts_with("https://") || !is_sha40(&source_commit) {
        return Err(String::from("readback_store_demo: invalid readback scope"));
    }
    let pods_out = Command::new("kubectl")
        .args(["get", "pods", "-A", "-o", "json"])
        .output()
        .map_err(|e| format!("kubectl get pods failed: {e}"))?;
    let pods_ok = pods_out.status.success();
    let pod_count = serde_json::from_slice::<Value>(&pods_out.stdout)
        .ok()
        .and_then(|v| v.get("items").and_then(Value::as_array).map(Vec::len))
        .unwrap_or(0);

    let health_ok = https_json_request(
        "GET",
        &format!("{}/health", store_front_url.trim_end_matches('/')),
        &[],
        None,
        15,
        1_000_000,
    )
    .is_ok();

    let evidence = json!({
        "cluster_name": cluster_name,
        "pods_observed": pod_count,
        "pods_query_ok": pods_ok,
        "recorded_at": utc_now_iso8601(),
        "resource_group": resource_group,
        "run_attempt": run_attempt,
        "run_id": run_id,
        "schema_version": 1,
        "source_commit": source_commit,
        "store_front_health_ok": health_ok,
    });
    if let Some(p) = output_path.parent() {
        fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
    }
    fs::write(&output_path, format!("{}\n", canonical_json_string(&evidence)))
        .map_err(|e| format!("write {}: {e}", output_path.display()))?;
    Ok(format!(
        "readback_store_demo: OK (pods={pod_count} health_ok={health_ok})"
    ))
}

// =========================================================================
// 3. scenario-lab-terraform-diagnostics
// =========================================================================

fn extract_plan_changes(plan: &Value) -> Result<BTreeMap<String, (Vec<String>, bool)>, String> {
    let mut out = BTreeMap::new();
    let arr = plan
        .get("resource_changes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for res in arr {
        let Some(change) = res.get("change").and_then(Value::as_object) else {
            return Err(String::from("plan JSON has an invalid resource change"));
        };
        let actions: Vec<String> = change
            .get("actions")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        let importing = change.get("importing").is_some_and(|v| !v.is_null());
        if !importing && (actions == ["no-op"] || actions == ["read"]) {
            continue;
        }
        let addr = res.get("address").and_then(Value::as_str).unwrap_or("").to_string();
        out.insert(addr, (actions, importing));
    }
    Ok(out)
}

pub fn check_plan_subset(reviewed: &Value, retry: &Value) -> Result<(String, Vec<String>), String> {
    let rev_changes = extract_plan_changes(reviewed)?;
    let rev_addrs: BTreeSet<String> = reviewed
        .get("resource_changes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|r| r.get("address").and_then(Value::as_str).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let retry_changes = extract_plan_changes(retry)?;
    let mut violations = Vec::new();
    let mut creates = 0_usize;
    let mut updates = 0_usize;
    let mut deletes = 0_usize;
    let mut imports = 0_usize;

    for (addr, (actions, importing)) in &retry_changes {
        if actions.as_slice() == ["create"] {
            creates += 1;
        }
        if actions.as_slice() == ["update"] {
            updates += 1;
        }
        if actions.iter().any(|a| a == "delete") {
            deletes += 1;
        }
        if *importing {
            imports += 1;
        }
        match rev_changes.get(addr) {
            None => {
                let reason = if rev_addrs.contains(addr) {
                    "action change"
                } else {
                    "new address"
                };
                violations.push(format!("{addr} ({reason})"));
            }
            Some((exp_actions, exp_imp)) => {
                if actions != exp_actions {
                    violations.push(format!("{addr} (action change)"));
                } else if *importing && !*exp_imp {
                    violations.push(format!("{addr} (new import)"));
                }
            }
        }
    }
    let summary = format!(
        "Scenario lab retry plan: {creates} create, {updates} update, {deletes} delete or replace, {imports} import."
    );
    Ok((summary, violations))
}

pub fn run_terraform_diagnostics_cli(args: &[String]) -> Result<String, String> {
    let mode = args
        .first()
        .map(String::as_str)
        .ok_or_else(|| String::from("usage: {plan|apply|authorization-only|plan-subset} ..."))?;
    if mode == "plan-subset" {
        let rev_p = args
            .get(1)
            .ok_or_else(|| String::from("reviewed plan JSON path required"))?;
        let ret_p = args
            .get(2)
            .ok_or_else(|| String::from("retry plan JSON path required"))?;
        let rev: Value = serde_json::from_str(
            &fs::read_to_string(rev_p).map_err(|e| format!("read {rev_p}: {e}"))?,
        )
        .map_err(|e| format!("parse {rev_p}: {e}"))?;
        let ret: Value = serde_json::from_str(
            &fs::read_to_string(ret_p).map_err(|e| format!("read {ret_p}: {e}"))?,
        )
        .map_err(|e| format!("parse {ret_p}: {e}"))?;
        let (summary, violations) = check_plan_subset(&rev, &ret)?;
        if !violations.is_empty() {
            return Err(format!(
                "{summary}\nscenario-lab retry plan leaves the reviewed plan: {}",
                violations.join("; ")
            ));
        }
        return Ok(summary);
    }

    let log_path = args
        .get(1)
        .ok_or_else(|| format!("Terraform {mode} diagnostic log path required"))?;
    let raw = fs::read_to_string(log_path)
        .map_err(|_| format!("Terraform {mode} diagnostic log unavailable."))?;
    let mut diagnostics = Vec::new();
    let mut auth_errors = 0_usize;
    let mut total_errors = 0_usize;
    for line in raw.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v.get("@level").and_then(Value::as_str) == Some("error") {
            total_errors += 1;
            let summary = v
                .pointer("/diagnostic/summary")
                .and_then(Value::as_str)
                .or_else(|| v.get("@message").and_then(Value::as_str))
                .unwrap_or("terraform error");
            let detail = v
                .pointer("/diagnostic/detail")
                .and_then(Value::as_str)
                .unwrap_or("");
            let combined = format!("{summary} {detail}");
            if combined.contains("AuthorizationFailed") || combined.contains("403") {
                auth_errors += 1;
            }
            diagnostics.push(format!("[{mode}] {summary}"));
        }
    }
    if mode == "authorization-only" {
        let eligible = total_errors > 0 && auth_errors == total_errors;
        if eligible {
            return Ok(String::from("Terraform apply diagnostic authorization-only: yes"));
        }
        return Err(String::from("Terraform apply diagnostic authorization-only: no"));
    }
    if diagnostics.is_empty() {
        Ok(format!("Terraform {mode} diagnostics: 0 error entries."))
    } else {
        Ok(diagnostics.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_subset_detects_new_addresses_and_accepts_exact_subset() {
        let reviewed = json!({
            "resource_changes": [
                {"address": "azurerm_resource_group.lab", "change": {"actions": ["create"]}},
                {"address": "azurerm_storage_account.lab", "change": {"actions": ["update"]}}
            ]
        });
        let ok_retry = json!({
            "resource_changes": [
                {"address": "azurerm_storage_account.lab", "change": {"actions": ["update"]}}
            ]
        });
        let (summary, violations) = check_plan_subset(&reviewed, &ok_retry).unwrap_or_default();
        assert!(violations.is_empty(), "{violations:?}");
        assert!(summary.contains("1 update"));

        let bad_retry = json!({
            "resource_changes": [
                {"address": "azurerm_public_ip.unexpected", "change": {"actions": ["create"]}}
            ]
        });
        let (_, bad_v) = check_plan_subset(&reviewed, &bad_retry).unwrap_or_default();
        assert_eq!(bad_v.len(), 1);
    }
}
