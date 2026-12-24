//! Azure CLI account sync, sign-in, and permission-probe targeting for Bootstrap `/setup`.
//!
//! Centralizes the "which subscription / resource group do we probe" resolution so preflight,
//! sign-in, provider registration, handoff verification, and Phase-2 Entra bind all use the
//! plan's requested subscription (not merely `az account show`'s default).

use super::*;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Resolved permission-probe target for the current session selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ProbeTarget {
    pub subscription_id: Option<String>,
    pub resource_group: String,
    pub runtime_platform: String,
    pub database_placement: String,
    pub network_access_mode: String,
}

impl ProbeTarget {
    /// Probe invalidation key: matrix + network mode + subscription.
    pub(super) fn matrix_key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.runtime_platform, self.database_placement, self.network_access_mode
        )
    }
}

/// Builds the probe target for `s`, using `sub_override` (else the session target subscription).
pub(super) fn probe_target_for(s: &BootstrapSessionState, sub_override: Option<&str>) -> ProbeTarget {
    let sub_id = sub_override
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .or_else(|| s.target_subscription().0);
    let sel = BootstrapMatrixSelection {
        runtime_platform: s.runtime_platform.clone(),
        database_placement: s.database_placement.clone(),
        deployment_mode: s.deployment_mode.clone(),
        region: s.region.clone(),
    };
    let planned = resolve_planned_resources_with_network(
        &sel,
        sub_id.as_deref(),
        s.resource_group.as_deref(),
        s.vnet_name.as_deref(),
        s.vnet_cidr.as_deref(),
        &s.network_access_mode,
        &s.naming,
    );
    let (eff_rg_base, _, _) =
        s.effective_resource_group_for(&s.runtime_platform, &s.region, sub_id.as_deref());
    let resource_group = planned
        .iter()
        .find(|r| r.key == "resource_group")
        .map(|r| r.name.clone())
        .unwrap_or(eff_rg_base);
    ProbeTarget {
        subscription_id: sub_id,
        resource_group,
        runtime_platform: s.runtime_platform.clone(),
        database_placement: s.database_placement.clone(),
        network_access_mode: s.network_access_mode.clone(),
    }
}

/// Runs the live read-only permission probe for `target` (no-op without a subscription).
pub(super) async fn run_permissions_probe(
    target: &ProbeTarget,
    user_key: Option<&str>,
) -> Option<AzurePermissionsProbe> {
    let sub = target.subscription_id.as_deref()?;
    probe_azure_bootstrap_permissions_for_target(
        sub,
        user_key,
        Some(target.resource_group.as_str()),
        &target.runtime_platform,
        &target.database_placement,
        &target.network_access_mode,
    )
    .await
}

/// Picks the subscription to probe after a sign-in refresh: the session's requested/plan
/// subscription when set, else the refreshed CLI default account.
pub(super) fn subscription_after_refresh(
    s: &BootstrapSessionState,
    refreshed: &[Value],
) -> Option<String> {
    s.requested_or_plan_subscription().or_else(|| {
        refreshed
            .first()
            .and_then(|a| a.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

/// Finds the tenant for `subscription_id` in already-known account rows.
pub(super) fn tenant_from_accounts(accounts: &[Value], subscription_id: &str) -> Option<String> {
    accounts.iter().find_map(|a| {
        let id = a
            .get("subscription_id")
            .or_else(|| a.get("id"))
            .and_then(Value::as_str)?;
        if id.eq_ignore_ascii_case(subscription_id) {
            a.get("tenant_id")
                .or_else(|| a.get("tenantId"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
        } else {
            None
        }
    })
}

/// Parses `az account list -o json` and returns the tenant of `subscription_id`.
#[must_use]
pub(super) fn tenant_from_account_list_json(raw: &Value, subscription_id: &str) -> Option<String> {
    raw.as_array()?.iter().find_map(|row| {
        let id = row.get("id").and_then(Value::as_str)?;
        if id.eq_ignore_ascii_case(subscription_id) {
            row.get("tenantId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
        } else {
            None
        }
    })
}

/// Resolves the tenant of a (non-default) subscription via `az account list` (cached, bounded).
pub(super) async fn lookup_subscription_tenant(subscription_id: &str) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let key = subscription_id.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().ok().and_then(|m| m.get(&key).cloned()) {
        return Some(hit);
    }
    if cfg!(test) || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1") {
        return None;
    }
    let mut cmd = tokio::process::Command::new("az");
    cmd.args(["account", "list", "--all", "--query", "[].{id:id,tenantId:tenantId}", "-o", "json"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(std::time::Duration::from_secs(8), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw: Value = serde_json::from_slice(&out.stdout).ok()?;
    let tenant = tenant_from_account_list_json(&raw, &key)?;
    if let Ok(mut m) = cache.lock() {
        m.insert(key, tenant.clone());
    }
    Some(tenant)
}

/// `accounts` (read-only refresh) and `login` (interactive / device-code) actions.
pub(super) async fn handle_accounts_or_login_action(
    ctx: &Arc<BootstrapContext>,
    action: &str,
    payload: &Map<String, Value>,
) -> Response {
    let req_tenant = payload.get("tenant_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let use_dc = payload.get("use_device_code").and_then(Value::as_bool).unwrap_or(false);
    let use_mi = payload.get("use_managed_identity").and_then(Value::as_bool).unwrap_or(false);
    let mi_id_raw = payload.get("managed_identity_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let mi_id = if use_mi {
        match mi_id_raw {
            Some(raw) => match validate_managed_identity_id(raw) {
                Ok(v) if !v.is_empty() => Some(v),
                Ok(_) => None,
                Err(code) => return json_resp(StatusCode::BAD_REQUEST, &json!({"error": code})),
            },
            None => None,
        }
    } else {
        None
    };
    let (already_signed_in, busy) = ctx
        .session
        .read()
        .map(|g| (!g.accounts.is_empty(), g.is_busy()))
        .unwrap_or((false, false));
    if action == "login" && busy {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "execution_already_running"}));
    }
    if action == "login" && use_mi {
        return diagnostics::handle_managed_identity_login_action(ctx, mi_id, req_tenant).await;
    }
    let active_entra = ctx.hub.entra_session.read().ok().and_then(|g| g.clone());
    let pref_user = if action == "accounts" { None } else { active_entra.as_ref().map(|e| e.principal.as_str()) };
    let pref_tid = if action == "accounts" { req_tenant.as_deref() } else { req_tenant.as_deref().or_else(|| active_entra.as_ref().map(|e| e.tenant_id.as_str())) };
    let force_interactive = action == "login" && (use_dc || req_tenant.is_some() || already_signed_in);
    let probed = if force_interactive {
        Vec::new()
    } else {
        probe_active_azure_accounts_with_preference(pref_user, pref_tid).await
    };
    if action == "login" && (force_interactive || probed.is_empty()) {
        return start_interactive_login(ctx, req_tenant, use_dc);
    }
    if let Some(first) = probed.first() {
        sync_hub_entra_from_account(&ctx.hub, first);
    }
    let target = ctx
        .session
        .read()
        .ok()
        .map(|s| probe_target_for(&s, subscription_after_refresh(&s, &probed).as_deref()));
    let user_key = probed.first().and_then(account_identity_key);
    let perm_probe = match target.as_ref() {
        Some(t) if !probed.is_empty() => run_permissions_probe(t, user_key.as_deref()).await,
        _ => None,
    };
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    if action == "login" && guard.is_busy() {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "execution_already_running"}));
    }
    if action == "login" && (guard.phase == "ready" || guard.deployment_ready) {
        guard.clear_completed_session_if_ready();
        guard.requested_subscription_id = None;
    }
    guard.accounts = probed;
    guard.synced_from_entra = false;
    guard.permissions_probe = perm_probe;
    if action == "login" || guard.phase == "idle" {
        guard.action = Some(action.to_string());
        guard.error_code = None;
        guard.message = if guard.accounts.is_empty() {
            String::from("No active Azure CLI subscription detected locally. Run `az login` and refresh.")
        } else if action == "login" {
            guard.push_log("info", "login", "Synced active Azure subscription with Lifecycle Hub session.");
            String::from("Signed in. Review the active subscription and choose AKS or ACA.")
        } else {
            guard.push_log("info", "accounts", "Refreshed active read-only Azure CLI subscription.");
            String::from("Active Azure subscription refreshed.")
        };
    } else {
        guard.push_log("info", "accounts", "Refreshed active read-only Azure CLI subscription.");
    }
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

fn start_interactive_login(
    ctx: &Arc<BootstrapContext>,
    req_tenant: Option<String>,
    use_dc: bool,
) -> Response {
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    if guard.is_busy() {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "execution_already_running"}));
    }
    if guard.phase == "ready" || guard.deployment_ready {
        guard.clear_completed_session_if_ready();
        guard.requested_subscription_id = None;
    }
    let restore_phase = if matches!(guard.phase.as_str(), "failed" | "blocked" | "interrupted") {
        guard.phase.clone()
    } else {
        String::from("idle")
    };
    let task_id = ctx.next_task_id();
    let login_gen = guard.bump_generation();
    guard.phase = String::from("working");
    guard.action = Some(String::from("login"));
    guard.error_code = None;
    let start_msg = String::from(if use_dc {
        "Starting Azure CLI device-code sign-in. Complete authentication in your browser."
    } else {
        "Opening Azure CLI sign-in on this workstation..."
    });
    guard.message = start_msg.clone();
    guard.push_log("info", "login", &start_msg);
    let resp_val = render_status_payload(&guard, &ctx.hub);
    let ctx_bg = Arc::clone(ctx);
    let handle = tokio::spawn(async move {
        let ctx_dc = Arc::clone(&ctx_bg);
        let res = run_az_login_interactive(req_tenant.as_deref(), use_dc, move |dc_msg| {
            if let Ok(mut s) = ctx_dc.session.write() {
                if s.session_generation == login_gen && s.phase == "working" {
                    s.message = dc_msg.clone();
                    s.push_log("info", "login", &dc_msg);
                }
            }
        })
        .await;
        let refreshed = probe_active_azure_accounts_with_preference(None, req_tenant.as_deref()).await;
        if let Some(first) = refreshed.first() {
            sync_hub_entra_from_account(&ctx_bg.hub, first);
        }
        let target = ctx_bg
            .session
            .read()
            .ok()
            .map(|s| probe_target_for(&s, subscription_after_refresh(&s, &refreshed).as_deref()));
        let user_key = refreshed.first().and_then(account_identity_key);
        let perm_probe = match target.as_ref() {
            Some(t) if !refreshed.is_empty() => run_permissions_probe(t, user_key.as_deref()).await,
            _ => None,
        };
        if let Ok(mut s) = ctx_bg.session.write() {
            if s.session_generation == login_gen && s.phase == "working" && s.action.as_deref() == Some("login") {
                s.accounts = refreshed;
                s.synced_from_entra = false;
                s.permissions_probe = perm_probe;
                s.phase = restore_phase;
                match res {
                    Ok(_) if !s.accounts.is_empty() => {
                        s.error_code = None;
                        s.message = String::from("Signed in. Review the active subscription and choose AKS or ACA.");
                        s.push_log("info", "login", "Azure CLI sign-in succeeded and subscription refreshed.");
                    }
                    Ok(_) => {
                        s.message = String::from("Signed in, but no enabled Azure subscription was returned. Refresh after selecting a subscription.");
                        s.push_log("warn", "login", "Azure sign-in completed with 0 subscriptions.");
                    }
                    Err(err) => {
                        let err_msg = format!("Azure sign-in did not complete ({err}). Run `az login` in a local terminal and refresh.");
                        s.error_code = Some(String::from("azure_login_failed"));
                        s.message = err_msg.clone();
                        s.push_log("error", "login", &err_msg);
                    }
                }
            }
        }
        ctx_bg.clear_active_task_if_matches(task_id);
    });
    ctx.set_active_task(task_id, handle);
    drop(guard);
    json_resp(StatusCode::OK, &resp_val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_resolution_prefers_matching_subscription_not_first_account() {
        let accounts = vec![
            json!({"id": "11111111-1111-1111-1111-111111111111", "subscription_id": "11111111-1111-1111-1111-111111111111", "tenant_id": "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa"}),
            json!({"id": "22222222-2222-2222-2222-222222222222", "subscription_id": "22222222-2222-2222-2222-222222222222", "tenant_id": "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb"}),
        ];
        assert_eq!(
            tenant_from_accounts(&accounts, "22222222-2222-2222-2222-222222222222").as_deref(),
            Some("bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb")
        );
        assert!(tenant_from_accounts(&accounts, "33333333-3333-3333-3333-333333333333").is_none());
        let listed = json!([
            {"id": "11111111-1111-1111-1111-111111111111", "tenantId": "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa"},
            {"id": "33333333-3333-3333-3333-333333333333", "tenantId": "cccccccc-cccc-cccc-cccc-cccccccccccc"}
        ]);
        assert_eq!(
            tenant_from_account_list_json(&listed, "33333333-3333-3333-3333-333333333333").as_deref(),
            Some("cccccccc-cccc-cccc-cccc-cccccccccccc")
        );
    }

    #[test]
    fn probe_target_uses_plan_subscription_over_cli_default() {
        let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
        s.accounts = vec![json!({"id": "11111111-1111-1111-1111-111111111111", "subscription_id": "11111111-1111-1111-1111-111111111111"})];
        assert_eq!(
            probe_target_for(&s, None).subscription_id.as_deref(),
            Some("11111111-1111-1111-1111-111111111111")
        );
        s.requested_subscription_id = Some(String::from("22222222-2222-2222-2222-222222222222"));
        assert_eq!(
            probe_target_for(&s, None).subscription_id.as_deref(),
            Some("22222222-2222-2222-2222-222222222222")
        );
        assert_eq!(
            subscription_after_refresh(&s, &s.accounts).as_deref(),
            Some("22222222-2222-2222-2222-222222222222")
        );
        let plan = resume::RetainedExecutionPlan {
            subscription_id: Some(String::from("33333333-3333-3333-3333-333333333333")),
            ..Default::default()
        };
        s.retained_plan = Some(plan);
        assert_eq!(
            s.target_subscription().0.as_deref(),
            Some("33333333-3333-3333-3333-333333333333")
        );
        let t = probe_target_for(&s, None);
        assert!(!t.resource_group.is_empty());
        assert!(t.matrix_key().contains(&s.network_access_mode));
    }
}
