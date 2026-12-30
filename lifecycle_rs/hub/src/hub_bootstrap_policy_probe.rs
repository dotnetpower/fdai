// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live, strictly read-only Azure Policy probes: assignment listing (with exemptions and
//! definition-default effect resolution), cached definition fetches via cloud-relative
//! `az rest` URLs, and zero-mutation ARM `deployment sub validate`.

use super::*;

fn definition_cache() -> &'static std::sync::Mutex<BTreeMap<String, Option<Value>>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<BTreeMap<String, Option<Value>>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(BTreeMap::new()))
}

/// Fetches a policy (set) definition via a cloud-relative ARM URL; results are cached per id.
async fn fetch_policy_definition_readonly(def_id: &str) -> Option<Value> {
    let key = def_id.to_ascii_lowercase();
    if let Some(hit) = definition_cache().lock().ok().and_then(|m| m.get(&key).cloned()) {
        return hit;
    }
    let fetched = fetch_policy_definition_uncached(def_id).await;
    if let Ok(mut m) = definition_cache().lock() {
        if m.len() < 256 {
            m.insert(key, fetched.clone());
        }
    }
    fetched
}

async fn fetch_policy_definition_uncached(def_id: &str) -> Option<Value> {
    if !def_id.starts_with('/') {
        return None;
    }
    // Relative URL: `az rest` prepends the active cloud's Resource Manager endpoint.
    let url = format!("{def_id}?api-version=2021-06-01");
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
    match validate_rg_arm_policy_readonly_outcome(subscription_id, rg_name, region, effective_tags)
        .await
    {
        ArmPolicyValidation::Conflict(diag) => Some(*diag),
        ArmPolicyValidation::Passed | ArmPolicyValidation::NotMeasured(_) => None,
    }
}

/// Outcome of the zero-mutation ARM validation (non-policy failures are `NotMeasured`).
#[derive(Clone, Debug)]
pub enum ArmPolicyValidation {
    Passed,
    Conflict(Box<crate::hub_bootstrap_exec::FailureClassification>),
    NotMeasured(String),
}

/// Like [`validate_rg_arm_policy_readonly`] but reports timeouts / permission or tooling
/// failures as `NotMeasured(reason)` instead of silently passing.
pub async fn validate_rg_arm_policy_readonly_outcome(
    subscription_id: &str,
    rg_name: &str,
    region: &str,
    effective_tags: &BTreeMap<String, String>,
) -> ArmPolicyValidation {
    let nm = |r: &str| ArmPolicyValidation::NotMeasured(r.to_string());
    let sub = subscription_id.trim();
    let rg = rg_name.trim();
    let loc = region.trim();
    if sub.is_empty() || rg.is_empty() || loc.is_empty() {
        return nm("arm_validate_missing_target");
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
    let Ok(body) = serde_json::to_vec(&template) else {
        return nm("arm_validate_template_error");
    };
    let tmp_guard = {
        use std::io::Write as _;
        use std::sync::atomic::{AtomicU64, Ordering};
        static ARM_VAL_SEQ: AtomicU64 = AtomicU64::new(0);
        let mut created = None;
        for _ in 0..8 {
            let seq = ARM_VAL_SEQ.fetch_add(1, Ordering::Relaxed);
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let candidate = std::env::temp_dir().join(format!(
                "fdai-dryrun-rg-validate-{}-{nonce}-{seq}.json",
                std::process::id()
            ));
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                opts.mode(0o600);
            }
            match opts.open(&candidate) {
                Ok(mut f) => {
                    if f.write_all(&body).is_err() || f.sync_all().is_err() {
                        let _ = std::fs::remove_file(&candidate);
                        return nm("arm_validate_tmp_write_failed");
                    }
                    created = Some(crate::hub_bootstrap_exec::EphemeralFileGuard::new(candidate));
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return nm("arm_validate_tmp_write_failed"),
            }
        }
        match created {
            Some(g) => g,
            None => return nm("arm_validate_tmp_write_failed"),
        }
    };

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
    .arg(tmp_guard.path())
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
    drop(tmp_guard);

    let out = match output {
        Ok(Ok(out)) => out,
        Ok(Err(_)) => return nm("arm_validate_exec_error"),
        Err(_) => return nm("arm_validate_timeout"),
    };
    if out.status.success() {
        return ArmPolicyValidation::Passed;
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
        return ArmPolicyValidation::Conflict(Box::new(diag));
    }
    if lower.contains("authorizationfailed") || lower.contains("forbidden") {
        return nm("arm_validate_forbidden");
    }
    nm("arm_validate_failed_non_policy")
}

/// URL of every assignment that applies to the target, also from management groups. The scope works
/// before the resource group exists. `az policy assignment list` leaves the inherited ones out and
/// prints an empty list for a resource group, so a company policy would look like no policy.
fn policy_assignments_url(subscription_id: &str, resource_group: Option<&str>) -> String {
    let group = resource_group
        .filter(|rg| rg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'(' | b')')))
        .map_or_else(String::new, |rg| format!("/resourceGroups/{rg}"));
    format!("/subscriptions/{subscription_id}{group}/providers/Microsoft.Authorization/policyAssignments?api-version=2023-04-01")
}

/// The flat form that the inspection reads: ARM keeps the settings under `properties`.
fn flatten_policy_assignments(page: &Value) -> Vec<Value> {
    let items = page.get("value").and_then(Value::as_array).or_else(|| page.as_array());
    items
        .into_iter()
        .flatten()
        .map(|item| {
            let mut flat = item.clone();
            if let (Some(out), Some(props)) = (flat.as_object_mut(), item.get("properties").and_then(Value::as_object)) {
                out.remove("properties");
                for (key, value) in props {
                    out.entry(key.clone()).or_insert_with(|| value.clone());
                }
            }
            flat
        })
        .collect()
}

async fn run_policy_assignment_list(
    subscription_id: &str,
    resource_group: Option<&str>,
) -> Result<Value, String> {
    let mut url = policy_assignments_url(subscription_id, resource_group);
    let mut found = Vec::new();
    for _ in 0..POLICY_ASSIGNMENT_PAGES_MAX {
        let mut cmd = Command::new("az");
        cmd.args(["rest", "--method", "get", "--url", &url, "-o", "json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let output = match tokio::time::timeout(Duration::from_secs(POLICY_PROBE_TIMEOUT_SECS), cmd.output()).await {
            Ok(Ok(out)) => out,
            Ok(Err(err)) => return Err(format!("az_policy_exec_error: {err}")),
            Err(_) => return Err(String::from("az_policy_probe_timeout")),
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("AuthorizationFailed") || stderr.contains("403") || stderr.contains("Forbidden") {
                return Err(String::from("policy_assignments_read_forbidden"));
            }
            return Err(String::from("az_policy_assignment_list_failed"));
        }
        let page = serde_json::from_slice::<Value>(&output.stdout).map_err(|_| String::from("az_policy_json_parse_failed"))?;
        found.extend(flatten_policy_assignments(&page));
        match page.get("nextLink").and_then(Value::as_str).filter(|next| next.starts_with("https://")) {
            Some(next) => url = next.to_string(),
            None => return Ok(Value::Array(found)),
        }
    }
    Err(String::from("az_policy_assignment_list_too_long"))
}

const POLICY_ASSIGNMENT_PAGES_MAX: usize = 10;

/// Runs a bounded, strictly read-only policy assignment probe against the target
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
    let (raw_val, exempted) = match fetch_policy_exemptions(subscription_id, clean_rg).await {
        Some(ex) => filter_exempted_assignments(
            &raw_val,
            &ex,
            &crate::hub_state::format_unix_rfc3339(crate::hub_state::now_unix_secs()),
        ),
        None => (raw_val, 0),
    };
    let mut inspection =
        inspect_policy_assignments_from_json_for_scope(&raw_val, Some(subscription_id), clean_rg);
    let effectless = effectless_constraint_definition_ids(&raw_val, &inspection);
    let mut raw_val = raw_val;
    if !effectless.is_empty() {
        let mut defaults: BTreeMap<String, String> = BTreeMap::new();
        let mut join_set = tokio::task::JoinSet::new();
        for def_id in effectless.into_iter().take(POLICY_EFFECT_DEFAULT_FETCH_MAX) {
            join_set.spawn(async move {
                let def = fetch_policy_definition_readonly(&def_id).await;
                (def_id, def)
            });
        }
        while let Some(res) = join_set.join_next().await {
            if let Ok((def_id, Some(def))) = res {
                if let Some(effect) = definition_default_effect(&def) {
                    defaults.insert(def_id.to_ascii_lowercase(), effect);
                }
            }
        }
        if !defaults.is_empty() {
            let (patched, resolved) = apply_definition_default_effects(&raw_val, &defaults);
            raw_val = patched;
            inspection = inspect_policy_assignments_from_json_for_scope(
                &raw_val,
                Some(subscription_id),
                clean_rg,
            );
            inspection.effects_resolved_from_definitions = resolved;
        }
    }
    inspection.exempted_assignments = exempted;
    let targets = collect_tag_policy_definition_targets(&raw_val, Some(subscription_id), clean_rg);
    if !targets.is_empty() {
        let mut join_set = tokio::task::JoinSet::new();
        for (def_id, params, is_set) in targets {
            join_set.spawn(async move {
                let def_json = fetch_policy_definition_readonly(&def_id).await;
                (def_json, params, is_set)
            });
        }
        let mut member_targets: Vec<(String, Option<Value>)> = Vec::new();
        while let Some(res) = join_set.join_next().await {
            if let Ok((Some(def_json), params, is_set)) = res {
                if is_set {
                    let props = def_json.get("properties").unwrap_or(&def_json);
                    let set_params = props.get("parameters");
                    if let Some(members) = props.get("policyDefinitions").and_then(Value::as_array) {
                        for member in members {
                            if member_targets.len() >= POLICY_SET_MEMBER_FETCH_MAX {
                                break;
                            }
                            let Some(mid) = member
                                .get("policyDefinitionId")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| {
                                    s.starts_with('/')
                                        && s.to_ascii_lowercase()
                                            .contains("/microsoft.authorization/policydefinitions/")
                                })
                            else {
                                continue;
                            };
                            let resolved_params = resolve_initiative_member_params(
                                member.get("parameters"),
                                params.as_ref(),
                                set_params,
                            );
                            member_targets.push((mid.to_string(), resolved_params));
                        }
                    }
                } else {
                    merge_policy_definition_rule_into_inspection(
                        &mut inspection,
                        &def_json,
                        params.as_ref(),
                        clean_rg,
                    );
                }
            }
        }
        if !member_targets.is_empty() {
            let mut mjoin = tokio::task::JoinSet::new();
            for (mid, mparams) in member_targets {
                mjoin.spawn(async move {
                    let def_json = fetch_policy_definition_readonly(&mid).await;
                    (def_json, mparams)
                });
            }
            while let Some(res) = mjoin.join_next().await {
                if let Ok((Some(def_json), mparams)) = res {
                    merge_policy_definition_rule_into_inspection(
                        &mut inspection,
                        &def_json,
                        mparams.as_ref(),
                        clean_rg,
                    );
                }
            }
        }
    }
    inspection
}


const POLICY_EFFECT_DEFAULT_FETCH_MAX: usize = 16;

/// Lists full exemptions at subscription (and RG) scope via cloud-relative `az rest` URLs.
async fn fetch_policy_exemptions(subscription_id: &str, resource_group: Option<&str>) -> Option<Value> {
    let mut scopes = vec![format!("/subscriptions/{subscription_id}")];
    if let Some(rg) = resource_group {
        if rg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'(' | b')')) {
            scopes.push(format!("/subscriptions/{subscription_id}/resourceGroups/{rg}"));
        }
    }
    let mut merged: Vec<Value> = Vec::new();
    let mut any_ok = false;
    for scope in scopes {
        let url = format!(
            "{scope}/providers/Microsoft.Authorization/policyExemptions?api-version=2022-07-01-preview&$filter=atScope()"
        );
        let mut cmd = Command::new("az");
        cmd.args(["rest", "--method", "get", "--url", &url, "-o", "json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let Ok(Ok(out)) =
            tokio::time::timeout(Duration::from_secs(POLICY_DEF_FETCH_TIMEOUT_SECS), cmd.output()).await
        else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        if let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) {
            any_ok = true;
            if let Some(arr) = v.get("value").and_then(Value::as_array) {
                merged.extend(arr.iter().cloned());
            }
        }
    }
    any_ok.then(|| json!({ "value": merged }))
}

/// Removes assignments fully covered by an unexpired exemption (partial exemptions that list
/// `policyDefinitionReferenceIds` are kept, conservatively). Returns `(filtered, removed)`.
#[must_use]
pub fn filter_exempted_assignments(raw: &Value, exemptions: &Value, now_rfc3339: &str) -> (Value, usize) {
    let Some(items) = raw.as_array() else {
        return (raw.clone(), 0);
    };
    let rows = exemptions
        .get("value")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| exemptions.as_array().cloned())
        .unwrap_or_default();
    let now_cmp: String = now_rfc3339.chars().take(19).collect();
    let exempt_ids: BTreeSet<String> = rows
        .iter()
        .filter_map(|ex| {
            let props = ex.get("properties").unwrap_or(ex);
            let partial = props
                .get("policyDefinitionReferenceIds")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty());
            let expired = props
                .get("expiresOn")
                .and_then(Value::as_str)
                .is_some_and(|e| e.chars().take(19).collect::<String>() <= now_cmp);
            if partial || expired {
                return None;
            }
            props
                .get("policyAssignmentId")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
        })
        .collect();
    if exempt_ids.is_empty() {
        return (raw.clone(), 0);
    }
    let mut removed = 0usize;
    let kept: Vec<Value> = items
        .iter()
        .filter(|item| {
            let id = item.get("id").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let hit = !id.is_empty() && exempt_ids.contains(&id);
            if hit {
                removed += 1;
            }
            !hit
        })
        .cloned()
        .collect();
    (Value::Array(kept), removed)
}

fn assignment_effect_param(item: &Value) -> Option<&Value> {
    item.get("parameters")
        .or_else(|| item.pointer("/properties/parameters"))
        .and_then(|p| p.get("effect").or_else(|| p.get("Effect")))
}

/// Definition ids (single policies, not initiatives) of matched constraints whose assignment
/// carries no explicit `effect` parameter value.
#[must_use]
pub fn effectless_constraint_definition_ids(raw: &Value, ins: &ReadOnlyPolicyInspection) -> Vec<String> {
    let names: BTreeSet<&str> = ins
        .constraints
        .iter()
        .filter(|c| c.effect.is_none())
        .map(|c| c.assignment_name.as_str())
        .collect();
    let mut out: Vec<String> = Vec::new();
    for item in raw.as_array().into_iter().flatten() {
        let name: String = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(80)
            .collect();
        if !names.contains(name.as_str()) || assignment_effect_param(item).is_some() {
            continue;
        }
        let Some(def_id) = item
            .get("policyDefinitionId")
            .or_else(|| item.pointer("/properties/policyDefinitionId"))
            .and_then(Value::as_str)
            .filter(|d| {
                d.starts_with('/')
                    && d.to_ascii_lowercase().contains("/microsoft.authorization/policydefinitions/")
            })
        else {
            continue;
        };
        if !out.iter().any(|x| x.eq_ignore_ascii_case(def_id)) {
            out.push(def_id.to_string());
        }
    }
    out
}

/// Effect a definition applies when the assignment does not set it: a literal
/// `policyRule.then.effect`, or the referenced parameter's `defaultValue`.
#[must_use]
pub fn definition_default_effect(def: &Value) -> Option<String> {
    let props = def.get("properties").unwrap_or(def);
    let then_effect = props.pointer("/policyRule/then/effect").and_then(Value::as_str)?;
    let t = then_effect.trim();
    let param_name = t
        .strip_prefix("[parameters('")
        .and_then(|r| r.strip_suffix("')]"))
        .map(str::to_string);
    let resolved = match param_name {
        Some(pname) => props
            .get("parameters")
            .and_then(|p| p.get(&pname))
            .and_then(|p| p.get("defaultValue"))
            .and_then(Value::as_str)
            .map(str::to_string)?,
        None if !t.starts_with('[') => t.to_string(),
        None => return None,
    };
    Some(resolved).filter(|e| !e.trim().is_empty())
}

/// Injects definition-default effects into assignments lacking `parameters.effect`.
#[must_use]
pub fn apply_definition_default_effects(raw: &Value, defaults: &BTreeMap<String, String>) -> (Value, usize) {
    let Some(items) = raw.as_array() else {
        return (raw.clone(), 0);
    };
    let mut resolved = 0usize;
    let patched = items
        .iter()
        .map(|item| {
            if assignment_effect_param(item).is_some() {
                return item.clone();
            }
            let def_id = item
                .get("policyDefinitionId")
                .or_else(|| item.pointer("/properties/policyDefinitionId"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let Some(effect) = defaults.get(&def_id) else {
                return item.clone();
            };
            resolved += 1;
            let mut out = item.clone();
            let in_props = out.get("parameters").is_none() && out.get("properties").is_some();
            let params = if in_props {
                out.pointer_mut("/properties").and_then(Value::as_object_mut)
            } else {
                out.as_object_mut()
            };
            if let Some(obj) = params {
                let entry = obj.entry("parameters").or_insert_with(|| json!({}));
                if !entry.is_object() {
                    *entry = json!({});
                }
                if let Some(pmap) = entry.as_object_mut() {
                    pmap.insert(String::from("effect"), json!({ "value": effect }));
                }
            }
            out
        })
        .collect();
    (Value::Array(patched), resolved)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn assignment(name: &str, def: &str, params: Value) -> Value {
        json!({
            "id": format!("/subscriptions/s/providers/Microsoft.Authorization/policyAssignments/{name}"),
            "name": name,
            "displayName": "Storage accounts should disable public network access",
            "policyDefinitionId": def,
            "enforcementMode": "Default",
            "scope": "/subscriptions/s",
            "parameters": params,
        })
    }

    #[test]
    fn assignments_from_a_management_group_are_read_for_the_resource_group() {
        assert_eq!(
            policy_assignments_url("s", Some("rg-x")),
            "/subscriptions/s/resourceGroups/rg-x/providers/Microsoft.Authorization/policyAssignments?api-version=2023-04-01"
        );
        assert!(!policy_assignments_url("s", Some("rg/x?")).contains("resourceGroups"));
        // The form that ARM returns: the settings are nested, and the scope is a management group.
        let page = json!({"value": [{
            "id": "/providers/Microsoft.Management/managementGroups/mg/providers/Microsoft.Authorization/policyAssignments/deny",
            "name": "deny",
            "properties": {
                "displayName": "Allowed locations", "enforcementMode": "Default",
                "scope": "/providers/Microsoft.Management/managementGroups/mg",
                "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/e56962a6-4747-49cd-b67b-bf8b01975c4c",
                "parameters": {"listOfAllowedLocations": {"value": ["japaneast"]}},
            },
        }]});
        let flat = Value::Array(flatten_policy_assignments(&page));
        assert_eq!(flat[0]["displayName"], "Allowed locations");
        assert!(flat[0].get("properties").is_none());
        let seen = inspect_policy_assignments_from_json_for_scope(&flat, Some("s"), Some("rg-x"));
        assert_eq!(seen.total_assignments_scanned, 1);
        assert!(seen.allowed_locations_restricted, "{seen:?}");
    }

    #[test]
    fn default_effect_from_definition_removes_audit_false_positive() {
        let def_id = "/providers/Microsoft.Authorization/policyDefinitions/pna-audit";
        let raw = json!([assignment("pna", def_id, json!({}))]);
        let before = inspect_policy_assignments_from_json(&raw);
        assert!(before.public_network_access_restricted, "effect-less assignment is conservatively blocking");
        let ids = effectless_constraint_definition_ids(&raw, &before);
        assert_eq!(ids, vec![def_id.to_string()]);
        let def = json!({"properties": {
            "parameters": {"effect": {"type": "String", "defaultValue": "Audit"}},
            "policyRule": {"if": {}, "then": {"effect": "[parameters('effect')]"}}
        }});
        assert_eq!(definition_default_effect(&def).as_deref(), Some("Audit"));
        assert_eq!(
            definition_default_effect(&json!({"properties": {"policyRule": {"then": {"effect": "deny"}}}})).as_deref(),
            Some("deny")
        );
        let mut defaults = BTreeMap::new();
        defaults.insert(def_id.to_ascii_lowercase(), String::from("Audit"));
        let (patched, n) = apply_definition_default_effects(&raw, &defaults);
        assert_eq!(n, 1);
        let after = inspect_policy_assignments_from_json(&patched);
        assert!(!after.public_network_access_restricted, "Audit default must not block: {after:?}");
    }

    #[test]
    fn exemptions_skip_fully_exempted_unexpired_assignments_and_truncation_is_reported() {
        let def_id = "/providers/Microsoft.Authorization/policyDefinitions/pna";
        let raw = json!([
            assignment("a1", def_id, json!({"effect": {"value": "Deny"}})),
            assignment("a2", def_id, json!({"effect": {"value": "Deny"}})),
            assignment("a3", def_id, json!({"effect": {"value": "Deny"}})),
        ]);
        let ex = json!({"value": [
            {"properties": {"policyAssignmentId": "/subscriptions/s/providers/Microsoft.Authorization/policyAssignments/A1"}},
            {"properties": {"policyAssignmentId": "/subscriptions/s/providers/Microsoft.Authorization/policyAssignments/a2", "expiresOn": "2020-01-01T00:00:00Z"}},
            {"properties": {"policyAssignmentId": "/subscriptions/s/providers/Microsoft.Authorization/policyAssignments/a3", "policyDefinitionReferenceIds": ["x"]}}
        ]});
        let (filtered, removed) = filter_exempted_assignments(&raw, &ex, "2026-12-24T00:00:00Z");
        assert_eq!(removed, 1);
        assert_eq!(filtered.as_array().unwrap().len(), 2);

        let many: Vec<Value> = (0..600)
            .map(|i| json!({"name": format!("n{i}"), "displayName": "x", "policyDefinitionId": "/p"}))
            .collect();
        let ins = inspect_policy_assignments_from_json(&Value::Array(many));
        assert!(ins.truncated);
        assert_eq!(ins.total_assignments_listed, 600);
        assert_eq!(ins.total_assignments_scanned, MAX_POLICY_ASSIGNMENTS_SCANNED);
        assert!(ins.recommendations.iter().any(|r| r.contains("truncated")));
    }

    #[test]
    fn tag_rule_for_other_resource_group_names_does_not_apply() {
        let tag = json!({"field": "tags['env']", "notIn": ["prd", "dev"]});
        let group = json!({"field": "type", "equals": "Microsoft.Resources/subscriptions/resourceGroups"});
        let required = |conditions: Vec<Value>, resource_group: Option<&str>| {
            let mut ins = inspect_policy_assignments_from_json(&json!([]));
            let def = json!({"properties": {
                "parameters": {"prefix": {"defaultValue": "sap-*"}},
                "policyRule": {"if": {"allOf": conditions}, "then": {"effect": "deny"}}
            }});
            merge_policy_definition_rule_into_inspection(&mut ins, &def, None, resource_group);
            ins.required_tags.contains(&String::from("env"))
        };
        let applies = |name: Value, resource_group: &str| {
            required(vec![group.clone(), name, tag.clone()], Some(resource_group))
        };
        for (name, matching, other) in [
            (json!({"field": "name", "like": "demo-*"}), "Demo-fdai-rg-prd", "fdai-rg-prd"),
            (json!({"field": "name", "equals": "demo-rg"}), "demo-rg", "demo-rg-2"),
            (json!({"field": "name", "in": ["a-rg", "b-rg"]}), "b-rg", "c-rg"),
            (json!({"field": "name", "contains": "-sap-"}), "x-sap-rg", "x-rg"),
            (json!({"field": "name", "notLike": "MC_*"}), "fdai-rg", "MC_fdai"),
            (json!({"field": "name", "notEquals": "NetworkWatcherRG"}), "fdai-rg", "NetworkWatcherRG"),
            (json!({"not": {"field": "name", "like": "MC_*"}}), "fdai-rg", "MC_fdai"),
            (json!({"field": "name", "like": "[parameters('prefix')]"}), "sap-rg", "fdai-rg"),
            (json!({"anyOf": [{"field": "name", "like": "a-*"}, {"field": "name", "like": "b-*"}]}), "b-rg", "c-rg"),
        ] {
            assert!(applies(name.clone(), matching), "{name} applies to {matching}");
            assert!(!applies(name.clone(), other), "{name} does not apply to {other}");
        }
        // A condition that cannot be decided keeps the tag requirement.
        for name in [
            json!({"field": "name", "like": "[concat('x', '-*')]"}),
            json!({"field": "name", "like": "[parameters('missing')]"}),
            json!({"field": "name", "match": "x-###"}),
        ] {
            assert!(applies(name.clone(), "fdai-rg"), "{name} is kept");
        }
        // Without the resource group type, the name belongs to some other resource.
        let name = json!({"field": "name", "like": "sap-*"});
        assert!(required(vec![name.clone(), tag.clone()], Some("fdai-rg")));
        assert!(required(vec![group.clone(), name, tag.clone()], None));
    }
}
