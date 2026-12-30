// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Subscription listing sources for the Azure scope dialog: live ARM rows and the CLI profile.
#![deny(clippy::all)]

use super::part7_azure_scope::{normalize_arm_subscription_row, run_az_list};
use super::*;

/// Lists the subscriptions in the signed-in Azure CLI profile, including those that are not
/// `Enabled`. `--all` also returns other clouds, which this ARM endpoint cannot reach.
pub(super) async fn list_cli_subscriptions() -> Result<Vec<Value>, &'static str> {
    let mut rows = run_az_list(&[
        "account",
        "list",
        "--all",
        "--only-show-errors",
        "-o",
        "json",
    ])
    .await?;
    rows.retain(is_public_cloud_row);
    Ok(rows)
}

fn is_public_cloud_row(row: &Value) -> bool {
    row.get("cloudName")
        .and_then(Value::as_str)
        .is_none_or(|cloud| cloud == "AzureCloud")
}

/// Live ARM rows are authoritative for the token's tenant. The CLI profile is a snapshot from the
/// last `az login`, so it only adds subscriptions of other tenants, which ARM cannot list here.
pub(super) fn merge_arm_and_cli_subscriptions(
    arm_rows: &[Value],
    cli_rows: Vec<Value>,
    token_tenant: Option<&str>,
) -> Vec<Value> {
    let mut rows: Vec<Value> = arm_rows
        .iter()
        .filter_map(normalize_arm_subscription_row)
        .collect();
    rows.extend(cli_rows.into_iter().filter(|row| {
        let tenant = row.get("tenantId").and_then(Value::as_str);
        match (tenant, token_tenant) {
            (Some(row_tenant), Some(token)) => !row_tenant.eq_ignore_ascii_case(token),
            _ => true,
        }
    }));
    rows
}

#[cfg(test)]
mod tests {
    use super::super::part7_azure_scope::project_subscriptions;
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn live_arm_listing_wins_over_the_cli_login_snapshot() {
        const NEW: &str = "00000000-0000-0000-0000-000000000001";
        const DISABLED: &str = "00000000-0000-0000-0000-000000000002";
        const REMOVED: &str = "00000000-0000-0000-0000-000000000003";
        const OTHER: &str = "00000000-0000-0000-0000-000000000004";
        const HOME_TENANT: &str = "00000000-0000-0000-0000-00000000000a";
        const OTHER_TENANT: &str = "00000000-0000-0000-0000-00000000000b";
        let arm = [
            json!({ "subscriptionId": NEW, "displayName": "example-new", "state": "Enabled" }),
            json!({ "subscriptionId": DISABLED, "displayName": "example-disabled", "state": "Disabled" }),
        ];
        let cli = vec![
            json!({ "id": DISABLED, "name": "stale", "state": "Enabled", "tenantId": HOME_TENANT }),
            json!({ "id": REMOVED, "name": "removed", "state": "Enabled", "tenantId": HOME_TENANT }),
            json!({ "id": OTHER, "name": "example-other", "state": "Enabled", "tenantId": OTHER_TENANT }),
        ];
        let rows = merge_arm_and_cli_subscriptions(&arm, cli, Some(HOME_TENANT));
        let projected = project_subscriptions(&rows, &BTreeMap::new());
        let ids: Vec<&str> = projected
            .iter()
            .filter_map(|s| s["subscriptionId"].as_str())
            .collect();
        assert_eq!(ids, [NEW, DISABLED, OTHER]);
        assert_eq!(projected[1]["state"], json!("Disabled"));
        assert_eq!(projected[1]["selectable"], json!(false));

        assert!(is_public_cloud_row(&json!({ "cloudName": "AzureCloud" })));
        assert!(!is_public_cloud_row(
            &json!({ "cloudName": "AzureUSGovernment" })
        ));
    }
}
