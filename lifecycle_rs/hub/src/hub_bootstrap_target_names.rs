// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Each install target has its own names. FDAI follows the naming rules of Step 2, and the always-on Hub
//! has names of its own. If the Hub took the names of the FDAI plan, it would use the resources of FDAI.

use super::{
    default_lifecycle_hub_app_name, default_lifecycle_hub_resource_group, resolve_planned_resources_with_network,
    validate_arm_name_for_key, BootstrapMatrixSelection, BootstrapSessionState, NamingConvention, PlannedResourceName,
};
use crate::hub_bootstrap_naming::{is_global_unique_key, max_len_for_key, region_short_token};
use serde_json::{json, Value};

const HUB_TARGET: &str = "lifecycle-hub";

/// The names of the install target that is not selected.
#[derive(Clone, Debug, Default)]
pub(super) struct TargetNames {
    resource_group: Option<String>,
    vnet_name: Option<String>,
    naming: NamingConvention,
}

impl TargetNames {
    pub(super) fn to_json(&self) -> Value {
        json!({"resource_group": self.resource_group, "vnet_name": self.vnet_name, "naming": self.naming})
    }
}

impl BootstrapSessionState {
    /// Selects the install target together with its names. The names of the other target are kept.
    pub(super) fn select_install_target(&mut self, target: &str) {
        if self.install_target == target {
            return;
        }
        self.install_target = target.to_string();
        std::mem::swap(&mut self.resource_group, &mut self.other_target_names.resource_group);
        std::mem::swap(&mut self.vnet_name, &mut self.other_target_names.vnet_name);
        std::mem::swap(&mut self.naming, &mut self.other_target_names.naming);
    }

    /// The resources of the selected target with their final names.
    pub(super) fn planned_resources(
        &self,
        sel: &BootstrapMatrixSelection,
        subscription_id: Option<&str>,
    ) -> Vec<PlannedResourceName> {
        planned_resources_for(
            &self.install_target,
            sel,
            subscription_id,
            self.resource_group.as_deref(),
            self.vnet_name.as_deref(),
            self.vnet_cidr.as_deref(),
            &self.network_access_mode,
            &self.naming,
            self.hub_app_name.as_deref(),
        )
    }
}

/// The resources of `install_target`. A Hub plan that carries naming rules keeps the names of these rules,
/// so an installation that stopped with such names can continue.
#[allow(clippy::too_many_arguments)]
pub(super) fn planned_resources_for(
    install_target: &str,
    sel: &BootstrapMatrixSelection,
    subscription_id: Option<&str>,
    resource_group: Option<&str>,
    vnet_name: Option<&str>,
    vnet_cidr: Option<&str>,
    network_access_mode: &str,
    naming: &NamingConvention,
    hub_app_name: Option<&str>,
) -> Vec<PlannedResourceName> {
    if install_target != HUB_TARGET || naming.is_custom_active() {
        return resolve_planned_resources_with_network(
            sel, subscription_id, resource_group, vnet_name, vnet_cidr, network_access_mode, naming,
        );
    }
    let group = default_lifecycle_hub_resource_group(&sel.region, subscription_id);
    // "<region>-<hash>", the same ending that deploy-lifecycle-hub-azure.sh gives its names.
    let ending = group.trim_start_matches("rg-fdai-hub-").to_string();
    let region = region_short_token(&sel.region);
    let row = |key: &str, category: &str, resource_type: &str, label: &str, label_ko: &str, own: String, entered: Option<&str>| {
        let entered = entered.map(str::trim).filter(|v| !v.is_empty() && *v != own);
        let name = entered.map_or(own, str::to_string);
        // The naming rules know no Hub resources, and the names of the same type follow the same limits.
        let rule = match key {
            "ca_hub" => "ca_console",
            "uami_hub" => "uami_console",
            other => other,
        };
        let error = validate_arm_name_for_key(rule, &name).err().map(str::to_string);
        PlannedResourceName {
            key: key.to_string(),
            category: category.to_string(),
            resource_type: resource_type.to_string(),
            label: label.to_string(),
            label_ko: label_ko.to_string(),
            name,
            source: String::from(if entered.is_some() { "override" } else { "caf" }),
            max_len: max_len_for_key(rule),
            global_unique: is_global_unique_key(key),
            valid: error.is_none(),
            error,
        }
    };
    let own = |prefix: &str| format!("{prefix}-fdai-hub-{ending}");
    let mut rows = vec![
        row("resource_group", "foundation", "Microsoft.Resources/resourceGroups", "Resource group", "리소스 그룹", group.clone(), resource_group),
        row("ca_hub", "compute", "Microsoft.App/containerApps", "Lifecycle Hub app", "Lifecycle Hub 앱",
            default_lifecycle_hub_app_name(&sel.region, subscription_id), hub_app_name),
        row("aca_env", "compute", "Microsoft.App/managedEnvironments", "Container Apps environment", "Container Apps 환경", own("cae"), None),
        row("log_analytics", "observability", "Microsoft.OperationalInsights/workspaces", "Log Analytics workspace", "Log Analytics 작업 영역", own("log"), None),
        row("app_insights", "observability", "Microsoft.Insights/components", "Application Insights", "Application Insights", own("appi"), None),
        row("key_vault", "security", "Microsoft.KeyVault/vaults", "Key Vault", "Key Vault", own("kv"), None),
        row("uami_hub", "identity", "Microsoft.ManagedIdentity/userAssignedIdentities", "Managed identity", "관리 ID", own("id"), None),
    ];
    if sel.database_placement == "postgres-flex" {
        rows.push(row("postgres", "database", "Microsoft.DBforPostgreSQL/flexibleServers", "Managed PostgreSQL", "관리형 PostgreSQL", own("psql"), None));
    } else {
        let account = format!("stfdaihub{ending}").chars().filter(char::is_ascii_alphanumeric).take(24).collect();
        rows.push(row("storage_account", "alphanumeric", "Microsoft.Storage/storageAccounts", "Storage account (/state)", "스토리지 계정 (/state)", account, None));
    }
    if network_access_mode != "public" {
        rows.push(row("vnet", "network", "Microsoft.Network/virtualNetworks", "Virtual Network (VNet)", "가상 네트워크 (VNet)", hub_vnet_name(&region), vnet_name));
        rows.push(row("subnet_aca", "subnet", "Microsoft.Network/virtualNetworks/subnets", "ACA infrastructure subnet", "ACA 인프라 서브넷", String::from("snet-fdai-hub-aca"), None));
        rows.push(row("subnet_pe", "subnet", "Microsoft.Network/virtualNetworks/subnets", "Private endpoint subnet", "프라이빗 엔드포인트 서브넷", String::from("snet-fdai-hub-pe"), None));
    }
    rows
}

/// The VNet name of the Hub deploy script. `region` is the short form.
pub(super) fn hub_vnet_name(region: &str) -> String {
    format!("vnet-fdai-hub-{region}")
}

#[cfg(test)]
#[path = "hub_bootstrap_target_names_tests.rs"]
mod tests;
