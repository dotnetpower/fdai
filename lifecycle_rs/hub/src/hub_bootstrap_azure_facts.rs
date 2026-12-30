// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-only facts that only Azure knows and that the setup checks need: the FDAI version that
//! already runs in the target resource group, and whether the entered Entra app exists.
//!
//! The record of this Hub is not enough for the version. A new Hub, or a Hub on another computer,
//! has no record of an installation that another Hub made.

use super::*;

const AZ_TIMEOUT_SECS: u64 = 25;

#[derive(Clone, Debug, Default)]
pub(super) struct AzureFacts {
    key: String,
    pub(super) installed_release: Option<String>,
    /// `None` when the directory cannot be read, so the answer is not known.
    pub(super) entra_app_exists: Option<bool>,
}

struct Inputs {
    key: String,
    subscription: String,
    tenant: Option<String>,
    resource_group: String,
    app_id: Option<String>,
}

fn inputs(s: &BootstrapSessionState) -> Option<Inputs> {
    if s.install_target == "lifecycle-hub" {
        return None;
    }
    let vnet_id = hub_discovery::target_vnet_id(s)?;
    let mut parts = vnet_id.split('/').skip(2).step_by(2);
    let (subscription, resource_group) = (parts.next()?.to_string(), parts.next()?.to_string());
    let app_id = s.console_entra_app_id.as_deref().map(str::trim).filter(|a| !a.is_empty()).map(str::to_string);
    let user = s.accounts.first().and_then(account_identity_key).unwrap_or_default();
    Some(Inputs {
        key: format!("{subscription}/{resource_group}/{}/{user}", app_id.as_deref().unwrap_or("")).to_ascii_lowercase(),
        tenant: accounts::subscription_tenant(s, &subscription),
        subscription,
        resource_group,
        app_id,
    })
}

/// Facts for the current inputs. Facts of earlier inputs are not used.
pub(super) fn current(s: &BootstrapSessionState) -> AzureFacts {
    inputs(s).filter(|i| i.key == s.azure_facts.key).map(|_| s.azure_facts.clone()).unwrap_or_default()
}

/// Reads the facts outside the session lock when the inputs changed or on refresh.
pub(super) async fn refresh(ctx: &Arc<BootstrapContext>, force_refresh: bool) {
    if cfg!(test) || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1") {
        return;
    }
    let wanted = {
        let Ok(guard) = ctx.session.read() else { return };
        let Some(wanted) = inputs(&guard) else { return };
        if wanted.key == guard.azure_facts.key && !force_refresh {
            return;
        }
        wanted
    };
    let (installed_release, entra_app_exists) = tokio::join!(
        crate::hub_azure_update::read_installed_release(&ctx.hub, &wanted.subscription, &wanted.resource_group),
        entra_app_exists(wanted.app_id.as_deref(), wanted.tenant.as_deref()),
    );
    if let Ok(mut guard) = ctx.session.write() {
        if inputs(&guard).is_some_and(|now| now.key == wanted.key) {
            guard.azure_facts = AzureFacts { key: wanted.key, installed_release, entra_app_exists };
        }
    }
}

async fn entra_app_exists(app_id: Option<&str>, tenant: Option<&str>) -> Option<bool> {
    let app_id = app_id?;
    let args = ["ad", "app", "show", "--id", app_id, "--query", "appId", "-o", "tsv", "--only-show-errors"];
    let found = crate::hub_azure_update::run_az_stdout(&args, AZ_TIMEOUT_SECS).await;
    // `az ad` asks the tenant of the default subscription, which can differ from the target tenant.
    let args = ["account", "show", "--query", "tenantId", "-o", "tsv", "--only-show-errors"];
    let asked = crate::hub_azure_update::run_az_stdout(&args, AZ_TIMEOUT_SECS).await.ok()?;
    if !tenant.is_some_and(|t| t.eq_ignore_ascii_case(asked.trim())) {
        return None;
    }
    classify_app_lookup(&found)
}

fn classify_app_lookup(found: &Result<String, String>) -> Option<bool> {
    match found {
        Ok(id) if !id.trim().is_empty() => Some(true),
        Err(e) if e.contains("does not exist") || e.contains("Request_ResourceNotFound") => Some(false),
        _ => None,
    }
}

/// Status, whether the row is only for reference, and the English and Korean text for an entered App ID.
pub(super) fn entered_app_row(app_id: &str, exists: Option<bool>) -> (&'static str, bool, String, String) {
    match exists {
        Some(true) => (
            "pass",
            true,
            format!("The Entra tenant has the app with the App ID {app_id}."),
            format!("Entra 테넌트에 App ID {app_id}인 앱이 있습니다."),
        ),
        Some(false) => (
            "fail",
            false,
            format!("The Entra tenant has no app with the App ID {app_id}. Correct the App ID in Step 2. A new app can take a few minutes to appear."),
            format!("Entra 테넌트에 App ID가 {app_id}인 앱이 없습니다. 2단계에서 App ID를 고치세요. 새로 만든 앱은 표시되기까지 몇 분 걸릴 수 있습니다."),
        ),
        None => (
            "unverified",
            true,
            format!("The App ID {app_id} is entered, but this account could not check that the app exists. Compare it with the App ID in the Entra admin center."),
            format!("App ID {app_id}이(가) 입력되었지만, 앱이 실제로 있는지는 이 계정으로 확인하지 못했습니다. Entra 관리 센터의 App ID와 같은지 확인하세요."),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_definite_answer_of_the_directory_says_that_the_app_is_missing() {
        let lookup = |r: Result<&str, &str>| classify_app_lookup(&r.map(String::from).map_err(String::from));
        assert_eq!(lookup(Ok("44444444-4444-4444-4444-444444444444\n")), Some(true));
        assert_eq!(lookup(Err("ERROR: Resource 'x' does not exist or one of its queried reference-property objects are not present.")), Some(false));
        assert_eq!(lookup(Err("ERROR: Insufficient privileges to complete the operation.")), None);
        assert_eq!(lookup(Err("az_command_timeout")), None);
        assert_eq!(lookup(Ok("")), None);
    }

    #[test]
    fn an_app_id_that_was_not_found_is_never_reported_as_set_up() {
        assert_eq!(entered_app_row("a", Some(false)).0, "fail");
        assert!(!entered_app_row("a", Some(false)).1);
        assert_eq!(entered_app_row("a", None).0, "unverified");
        assert_eq!(entered_app_row("a", Some(true)).0, "pass");
    }
}
