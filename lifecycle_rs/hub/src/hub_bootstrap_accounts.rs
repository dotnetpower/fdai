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

/// Picks the subscription to probe after a sign-in refresh: the retained plan's subscription, else
/// the operator's choice while the new identity can still use it, else the refreshed CLI default.
pub(super) fn subscription_after_refresh(
    s: &BootstrapSessionState,
    refreshed: &[Value],
    subscriptions: &[Value],
) -> Option<String> {
    let kept = s
        .requested_or_plan_subscription()
        .filter(|id| s.retained_plan.is_some() || find_row(subscriptions, id).is_some());
    kept.or_else(|| {
        refreshed
            .first()
            .and_then(|a| a.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

fn row_text<'a>(row: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| row.pointer(k).and_then(Value::as_str))
        .unwrap_or("")
        .trim()
}

fn find_row<'a>(rows: &'a [Value], subscription_id: &str) -> Option<&'a Value> {
    rows.iter().find(|r| row_text(r, &["/id"]).eq_ignore_ascii_case(subscription_id.trim()))
}

/// Subscriptions the operator can select: the active account first, then every other enabled
/// subscription of the same identity in the same tenant. `rows` is `az account list` output or
/// already-normalized account rows.
#[must_use]
pub(super) fn selectable_subscriptions(accounts: &[Value], rows: &[Value]) -> Vec<Value> {
    let Some(active) = accounts.first() else {
        return Vec::new();
    };
    let to_entry = |row: &Value| {
        json!({
            "id": row_text(row, &["/id"]),
            "name": row_text(row, &["/name"]),
            "tenant_id": row_text(row, &["/tenant_id", "/tenantId"]),
        })
    };
    let identity = |row: &Value| {
        (
            row_text(row, &["/tenant_id", "/tenantId"]).to_ascii_lowercase(),
            row_text(row, &["/user/name", "/user"]).to_ascii_lowercase(),
            row_text(row, &["/assigned_identity_info", "/user/assignedIdentityInfo"]).to_ascii_lowercase(),
        )
    };
    let active_identity = identity(active);
    let mut listed = vec![to_entry(active)];
    let mut others: Vec<Value> = Vec::new();
    for row in rows {
        let (id, name) = (row_text(row, &["/id"]), row_text(row, &["/name"]));
        let state = row_text(row, &["/state"]);
        let usable = !active_identity.0.is_empty()
            && identity(row) == active_identity
            && (state.is_empty() || state.eq_ignore_ascii_case("enabled"))
            && validate_azure_subscription_id(id).is_ok_and(|v| !v.is_empty())
            && !name.is_empty()
            // `az login --allow-no-subscriptions` lists the tenant itself as a pseudo subscription.
            && !id.eq_ignore_ascii_case(&active_identity.0);
        if usable && find_row(&listed, id).is_none() && find_row(&others, id).is_none() {
            others.push(to_entry(row));
        }
    }
    others.sort_by_key(|r| (row_text(r, &["/name"]).to_lowercase(), row_text(r, &["/id"]).to_string()));
    listed.extend(others);
    listed
}

/// Read-only `az account list`. `all` also returns disabled subscriptions and other clouds.
async fn az_account_list(all: bool) -> Option<Value> {
    if cfg!(test) || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1") {
        return None;
    }
    let mut cmd = tokio::process::Command::new("az");
    cmd.args(["account", "list"]);
    if all {
        cmd.arg("--all");
    }
    cmd.args(["--query", "[].{id:id,name:name,state:state,tenantId:tenantId,user:user}", "-o", "json"])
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
    serde_json::from_slice(&out.stdout).ok()
}

/// Lists the selectable subscriptions of the active account. Without a listing only the active
/// subscription can be selected.
pub(super) async fn list_subscriptions(accounts: &[Value]) -> Vec<Value> {
    if accounts.is_empty() {
        return Vec::new();
    }
    let listed = az_account_list(false).await;
    let rows = listed.as_ref().and_then(Value::as_array).map_or(accounts, Vec::as_slice);
    selectable_subscriptions(accounts, rows)
}

/// The listed subscriptions, or the account rows when nothing was listed.
pub(super) fn known_subscriptions(s: &BootstrapSessionState) -> &[Value] {
    if s.subscriptions.is_empty() { &s.accounts } else { &s.subscriptions }
}

/// Registers every listed subscription, so the support log masks its ID and name.
pub(super) fn register_subscription_names(s: &BootstrapSessionState, masker: &mut support_log::SupportLogMasker) {
    for row in s.accounts.iter().chain(&s.subscriptions) {
        masker.register_identifier("sub", row_text(row, &["/id"]), "uuids");
        masker.register_identifier("sub-name", row_text(row, &["/name"]), "identifiers");
    }
}

/// Finds a listed subscription and returns its ID as Azure spells it, and its name.
pub(super) fn find_subscription(s: &BootstrapSessionState, subscription_id: &str) -> Option<(String, Option<String>)> {
    let row = find_row(known_subscriptions(s), subscription_id)?;
    let name = row_text(row, &["/name"]);
    Some((row_text(row, &["/id"]).to_string(), (!name.is_empty()).then(|| name.to_string())))
}

pub(super) fn subscription_tenant(s: &BootstrapSessionState, subscription_id: &str) -> Option<String> {
    tenant_from_accounts(known_subscriptions(s), subscription_id)
}

/// Preflight row of the target subscription: status, then English and Korean detail.
pub(super) fn subscription_check(s: &BootstrapSessionState) -> (&'static str, String, String) {
    let (target_id, name) = s.target_subscription();
    let (Some(id), false) = (target_id, s.accounts.is_empty()) else {
        return (
            "warn",
            String::from("No subscription refreshed yet; click 'Refresh active subscription' or sign in."),
            String::from("연결된 구독이 아직 없습니다. '현재 구독 새로 고침' 또는 Azure 로그인을 실행하세요."),
        );
    };
    if find_subscription(s, &id).is_none() {
        return (
            "warn",
            format!("The signed-in account does not list subscription {id}. Sign in with an account that can use it."),
            format!("로그인한 계정의 구독 목록에 {id}가 없습니다. 이 구독을 사용할 수 있는 계정으로 로그인하세요."),
        );
    }
    let name = name.unwrap_or_default();
    let count = known_subscriptions(s).len();
    (
        "pass",
        format!("{name} ({id}); {count} subscription(s) available to this account"),
        format!("{name} ({id}) · 이 계정에서 선택할 수 있는 구독 {count}개"),
    )
}

/// Applies `subscription_id` of a configure or install request. An empty value selects the active
/// subscription. A retained plan keeps its own subscription.
pub(super) fn select_subscription(
    s: &mut BootstrapSessionState,
    value: &Value,
) -> Result<(), (StatusCode, &'static str)> {
    let invalid = (StatusCode::UNPROCESSABLE_ENTITY, "invalid_subscription_id");
    let raw = if value.is_null() { "" } else { value.as_str().ok_or(invalid)? };
    let id = validate_azure_subscription_id(raw).map_err(|_| invalid)?;
    if let Some(planned) = s.retained_plan.as_ref().and_then(|p| p.subscription_id.as_deref()) {
        return if id.is_empty() || planned.eq_ignore_ascii_case(&id) {
            Ok(())
        } else {
            Err((StatusCode::CONFLICT, "subscription_locked_by_plan"))
        };
    }
    if id.is_empty() {
        s.requested_subscription_id = None;
        return Ok(());
    }
    if s.accounts.is_empty() {
        // Nobody is signed in, so there is no list yet. `apply_accounts` checks the choice at sign-in.
        s.requested_subscription_id = Some(id);
        return Ok(());
    }
    let Some((listed_id, _)) = find_subscription(s, &id) else {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "subscription_not_available"));
    };
    // The active subscription stays the default, so it keeps following the Azure CLI.
    let is_active = s.active_subscription().0.as_deref() == Some(listed_id.as_str());
    s.requested_subscription_id = (!is_active).then_some(listed_id);
    Ok(())
}

/// Discards the pending review and every cached check when the target is no longer `previous`.
pub(super) fn void_checks_if_target_changed(s: &mut BootstrapSessionState, previous: Option<&str>) {
    let current = s.target_subscription().0;
    let changed = match (previous, current.as_deref()) {
        (Some(a), Some(b)) => !a.eq_ignore_ascii_case(b),
        _ => false,
    };
    if !changed {
        return;
    }
    s.review = None;
    s.review_id = None;
    s.review_nonce = None;
    s.review_expires_at_unix = None;
    s.permissions_probe = None;
    s.network_test = network_test::NetworkTestState::default();
    s.dry_run = None;
    if s.phase == "review" {
        s.phase = String::from("idle");
        s.request_id = None;
    }
}

/// Stores a refreshed identity. A choice that this identity cannot use falls back to the active
/// subscription, unless a retained plan or a running job still owns it.
pub(super) fn apply_accounts(s: &mut BootstrapSessionState, accounts: Vec<Value>, subscriptions: Vec<Value>) {
    let previous = s.target_subscription().0;
    s.accounts = accounts;
    s.subscriptions = subscriptions;
    s.synced_from_entra = false;
    if s.accounts.is_empty() || s.retained_plan.is_some() || s.is_busy() {
        return;
    }
    let unlisted = s
        .requested_subscription_id
        .as_deref()
        .is_some_and(|id| find_subscription(s, id).is_none());
    if unlisted {
        s.requested_subscription_id = None;
        s.push_log("warn", "accounts", "The selected subscription is not available to this account. Setup now targets the active subscription.");
    }
    void_checks_if_target_changed(s, previous.as_deref());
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
    let raw = az_account_list(true).await?;
    let tenant = tenant_from_account_list_json(&raw, &key)?;
    if let Ok(mut m) = cache.lock() {
        m.insert(key, tenant.clone());
    }
    Some(tenant)
}

/// Enabled subscriptions of exactly this user in exactly this tenant, active one first.
fn rows_of_identity(rows: Vec<Value>, principal: &str, tenant_id: &str) -> Vec<Value> {
    rows.into_iter()
        .filter(|r| {
            row_text(r, &["/user"]).eq_ignore_ascii_case(principal)
                && row_text(r, &["/tenant_id"]).eq_ignore_ascii_case(tenant_id)
                && (row_text(r, &["/state"]).is_empty() || row_text(r, &["/state"]).eq_ignore_ascii_case("enabled"))
        })
        .collect()
}

/// One-click sign-in: connects an account that Azure CLI already holds on this workstation.
///
/// It reads the CLI profile only, so it answers without a browser or an Azure call. The permission
/// probe is cleared here and the next preflight request runs it for the new identity.
///
/// `check_sign_in` is for the page that connects without a click: nobody chose this account, so an
/// expired sign-in must send the operator to the sign-in button instead of failing in a later step.
async fn connect_workstation_account(ctx: &Arc<BootstrapContext>, requested: &Value, check_sign_in: bool) -> Response {
    let principal = row_text(requested, &["/principal"]);
    let tenant_id = row_text(requested, &["/tenant_id"]);
    if principal.is_empty() || principal.len() > 256 || tenant_id.is_empty()
        || validate_optional_uuid(tenant_id, "invalid_workstation_account").is_err() {
        return json_resp(StatusCode::BAD_REQUEST, &json!({"error": "invalid_workstation_account"}));
    }
    let detected = crate::hub_security_helpers::detect_workstation_accounts();
    let known = detected.iter().any(|a| {
        row_text(a, &["/principal"]).eq_ignore_ascii_case(principal)
            && row_text(a, &["/tenant_id"]).eq_ignore_ascii_case(tenant_id)
    });
    let rows = if known {
        rows_of_identity(probe_workstation_azure_accounts(Some(principal), Some(tenant_id)), principal, tenant_id)
    } else {
        Vec::new()
    };
    if check_sign_in {
        if let Some(first) = rows.first() {
            if !crate::hub_bootstrap_identity::sign_in_is_usable(row_text(first, &["/id"])).await {
                return json_resp(StatusCode::CONFLICT, &json!({"error": "workstation_sign_in_expired"}));
            }
        }
    }
    connect_account_rows(ctx, rows)
}

fn connect_account_rows(ctx: &Arc<BootstrapContext>, rows: Vec<Value>) -> Response {
    let Some(first) = rows.first().cloned() else {
        return json_resp(StatusCode::NOT_FOUND, &json!({"error": "workstation_account_not_found"}));
    };
    let subscriptions = selectable_subscriptions(&rows, &rows);
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    if guard.is_busy() {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "execution_already_running"}));
    }
    guard.clear_completed_session_if_ready();
    guard.bump_generation();
    sync_hub_entra_from_account(&ctx.hub, &first);
    apply_accounts(&mut guard, vec![first], subscriptions);
    guard.permissions_probe = None;
    guard.action = Some(String::from("login"));
    guard.error_code = None;
    guard.message = String::from("Signed in. Review the active subscription and choose AKS or ACA.");
    guard.push_log("info", "login", "Connected an account from the local Azure CLI profile.");
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

/// `accounts` (read-only refresh) and `login` (one-click, interactive or device-code) actions.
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
    if let Some(requested) = payload.get("workstation_account").filter(|_| action == "login") {
        let check = payload.get("check_sign_in").and_then(Value::as_bool).unwrap_or(false);
        return connect_workstation_account(ctx, requested, check).await;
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
    let subscriptions = list_subscriptions(&probed).await;
    if let Some(first) = probed.first() {
        sync_hub_entra_from_account(&ctx.hub, first);
    }
    let target = ctx
        .session
        .read()
        .ok()
        .map(|s| probe_target_for(&s, subscription_after_refresh(&s, &probed, &subscriptions).as_deref()));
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
    }
    apply_accounts(&mut guard, probed, subscriptions);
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
        let subscriptions = list_subscriptions(&refreshed).await;
        if let Some(first) = refreshed.first() {
            sync_hub_entra_from_account(&ctx_bg.hub, first);
        }
        let target = ctx_bg
            .session
            .read()
            .ok()
            .map(|s| probe_target_for(&s, subscription_after_refresh(&s, &refreshed, &subscriptions).as_deref()));
        let user_key = refreshed.first().and_then(account_identity_key);
        let perm_probe = match target.as_ref() {
            Some(t) if !refreshed.is_empty() => run_permissions_probe(t, user_key.as_deref()).await,
            _ => None,
        };
        if let Ok(mut s) = ctx_bg.session.write() {
            if s.session_generation == login_gen && s.phase == "working" && s.action.as_deref() == Some("login") {
                s.phase = restore_phase;
                apply_accounts(&mut s, refreshed, subscriptions);
                s.permissions_probe = perm_probe;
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
#[allow(clippy::expect_used, clippy::unwrap_used)]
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
            subscription_after_refresh(&s, &s.accounts, &[json!({"id": "22222222-2222-2222-2222-222222222222"})]).as_deref(),
            Some("22222222-2222-2222-2222-222222222222")
        );
        // An account that cannot use the choice is probed on its own subscription.
        assert_eq!(
            subscription_after_refresh(&s, &s.accounts, &s.accounts).as_deref(),
            Some("11111111-1111-1111-1111-111111111111")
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

    const SUB_A: &str = "11111111-1111-1111-1111-111111111111";
    const SUB_B: &str = "22222222-2222-2222-2222-222222222222";
    const SUB_C: &str = "33333333-3333-3333-3333-333333333333";
    const TENANT: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";

    fn account(id: &str, name: &str) -> Value {
        json!({"id": id, "name": name, "tenant_id": TENANT, "user": "ops@example.com", "state": "Enabled"})
    }

    fn signed_in() -> BootstrapSessionState {
        let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
        let accounts = vec![account(SUB_A, "Hub")];
        let subscriptions = selectable_subscriptions(&accounts, &[account(SUB_A, "Hub"), account(SUB_B, "Spoke")]);
        apply_accounts(&mut s, accounts, subscriptions);
        s
    }

    #[test]
    fn selectable_subscriptions_keep_the_active_one_first_and_only_the_same_identity() {
        let row = |id: &str, name: &str, state: &str, tenant: &str, user: &str| {
            json!({"id": id, "name": name, "state": state, "tenantId": tenant, "user": {"name": user, "type": "user"}})
        };
        let other_tenant = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
        let rows = vec![
            row(SUB_C, "Zeta", "Enabled", TENANT, "OPS@example.com"),
            row(SUB_B, "Alpha", "Enabled", TENANT, "ops@example.com"),
            row(SUB_A, "Hub", "Enabled", TENANT, "ops@example.com"),
            row(SUB_B, "Alpha", "Enabled", TENANT, "ops@example.com"),
            row("44444444-4444-4444-4444-444444444444", "Off", "Disabled", TENANT, "ops@example.com"),
            row("55555555-5555-5555-5555-555555555555", "Elsewhere", "Enabled", other_tenant, "ops@example.com"),
            row("66666666-6666-6666-6666-666666666666", "Someone", "Enabled", TENANT, "other@example.com"),
            row(TENANT, "N/A(tenant level account)", "Enabled", TENANT, "ops@example.com"),
        ];
        let listed = selectable_subscriptions(&[account(SUB_A, "Hub")], &rows);
        let ids: Vec<_> = listed.iter().filter_map(|r| r["id"].as_str()).collect();
        assert_eq!(ids, [SUB_A, SUB_B, SUB_C]);
        assert_eq!(listed[1], json!({"id": SUB_B, "name": "Alpha", "tenant_id": TENANT}));
        assert!(selectable_subscriptions(&[], &rows).is_empty());

        // Two user-assigned identities share the CLI user name, so the identity must match too.
        let mut uami = account(SUB_A, "Hub");
        uami["user"] = json!("userAssignedIdentity");
        uami["assigned_identity_info"] = json!("MSIClient-one");
        let mi_row = |id: &str, info: &str| {
            json!({"id": id, "name": id, "state": "Enabled", "tenantId": TENANT,
                   "user": {"name": "userAssignedIdentity", "assignedIdentityInfo": info}})
        };
        let listed = selectable_subscriptions(&[uami], &[mi_row(SUB_B, "MSIClient-one"), mi_row(SUB_C, "MSIClient-two")]);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1]["id"], SUB_B);
    }

    #[test]
    fn only_a_listed_subscription_can_be_selected() {
        let mut s = signed_in();
        assert_eq!(select_subscription(&mut s, &json!(SUB_B)), Ok(()));
        assert_eq!(s.target_subscription(), (Some(String::from(SUB_B)), Some(String::from("Spoke"))));
        assert_eq!(
            select_subscription(&mut s, &json!(SUB_C)),
            Err((StatusCode::UNPROCESSABLE_ENTITY, "subscription_not_available"))
        );
        assert_eq!(select_subscription(&mut s, &json!(7)), Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_subscription_id")));
        assert_eq!(s.target_subscription().0.as_deref(), Some(SUB_B));
        // The active subscription is the default, not a pinned choice.
        assert_eq!(select_subscription(&mut s, &json!(SUB_A)), Ok(()));
        assert!(s.requested_subscription_id.is_none());

        s.retained_plan = Some(resume::RetainedExecutionPlan {
            subscription_id: Some(String::from(SUB_B)),
            ..Default::default()
        });
        assert_eq!(select_subscription(&mut s, &json!(SUB_B)), Ok(()));
        assert_eq!(
            select_subscription(&mut s, &json!(SUB_A)),
            Err((StatusCode::CONFLICT, "subscription_locked_by_plan"))
        );
        assert_eq!(s.target_subscription().0.as_deref(), Some(SUB_B));
    }

    #[test]
    fn signing_in_without_access_to_the_choice_returns_to_the_active_subscription() {
        let mut s = signed_in();
        select_subscription(&mut s, &json!(SUB_B)).unwrap();
        s.phase = String::from("review");
        s.review = Some(json!({"id": "rev-1"}));
        // A refresh by the same identity keeps the choice and the review.
        let subscriptions = s.subscriptions.clone();
        apply_accounts(&mut s, vec![account(SUB_A, "Hub")], subscriptions);
        assert_eq!(s.target_subscription().0.as_deref(), Some(SUB_B));
        assert!(s.review.is_some());

        let other = vec![account(SUB_C, "Other")];
        apply_accounts(&mut s, other.clone(), other.clone());
        assert_eq!(s.target_subscription().0.as_deref(), Some(SUB_C));
        assert!(s.review.is_none());
        assert_eq!(s.phase, "idle");

        // A retained plan keeps its subscription, and the setup check says that the account lacks it.
        s.retained_plan = Some(resume::RetainedExecutionPlan {
            subscription_id: Some(String::from(SUB_B)),
            ..Default::default()
        });
        apply_accounts(&mut s, other.clone(), other);
        assert_eq!(s.target_subscription().0.as_deref(), Some(SUB_B));
        assert_eq!(subscription_check(&s).0, "warn");
    }

    #[test]
    fn support_log_masks_every_listed_subscription() {
        let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
        let mut s = signed_in();
        s.push_log("info", "configure", &format!("target {SUB_B} instead of {SUB_A}"));
        let log = support_log::build_bootstrap_support_log(&s, &hub, "all").to_string();
        assert!(log.contains("instead of"), "{log}");
        assert!(!log.contains(SUB_A) && !log.contains(SUB_B), "{log}");
    }

    #[tokio::test]
    async fn one_click_sign_in_connects_only_the_exact_identity_and_defers_the_probe() {
        let mut other_user = account(SUB_C, "Someone");
        other_user["user"] = json!("other@example.com");
        let mut other_tenant = account("44444444-4444-4444-4444-444444444444", "Elsewhere");
        other_tenant["tenant_id"] = json!("bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb");
        let mut disabled = account("55555555-5555-5555-5555-555555555555", "Off");
        disabled["state"] = json!("Disabled");
        let rows = rows_of_identity(
            vec![account(SUB_A, "Hub"), other_user, other_tenant, disabled, account(SUB_B, "Spoke")],
            "OPS@example.com",
            TENANT,
        );
        let ids: Vec<_> = rows.iter().filter_map(|r| r["id"].as_str()).collect();
        assert_eq!(ids, [SUB_A, SUB_B]);

        let ctx = Arc::new(BootstrapContext {
            hub: LifecycleHubState::open_ephemeral("http://127.0.0.1:8022"),
            session: std::sync::RwLock::new(new_bootstrap_session(BootstrapDefaults::from_env())),
            active_task_seq: std::sync::atomic::AtomicU64::new(0),
            active_task: Mutex::new(None),
            checkpoint_path: None,
            checkpoint_io_lock: Arc::new(Mutex::new(())),
            test_script_override: None,
        });
        assert_eq!(connect_account_rows(&ctx, Vec::new()).status(), StatusCode::NOT_FOUND);
        assert_eq!(connect_account_rows(&ctx, rows.clone()).status(), StatusCode::OK);
        {
            let mut s = ctx.session.write().unwrap();
            assert_eq!(s.accounts.len(), 1);
            assert_eq!(s.subscriptions.len(), 2);
            assert_eq!(s.target_subscription().0.as_deref(), Some(SUB_A));
            assert!(s.permissions_probe.is_none());
            s.phase = String::from("working");
        }
        assert_eq!(ctx.hub.entra_session.read().unwrap().as_ref().unwrap().principal, "ops@example.com");
        assert_eq!(connect_account_rows(&ctx, rows).status(), StatusCode::CONFLICT);

        for bad in [json!({}), json!({"principal": "ops@example.com", "tenant_id": "not-a-tenant"})] {
            assert_eq!(connect_workstation_account(&ctx, &bad, true).await.status(), StatusCode::BAD_REQUEST);
        }
    }
}
