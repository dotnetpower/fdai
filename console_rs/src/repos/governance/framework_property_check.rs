// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Exact selection of the live property check that really answers a framework control.
//!
//! A control is evaluated only when both its target service and the measured property are named.
//! The service comes from the catalogue area when it carries an Azure resource type (WARA), and
//! from whole words in the title otherwise. Everything else stays "not evaluated": a check on a
//! different service or a different property is neither a pass nor a violation.

use super::cve_scope_precision::contains_word_token;

/// The property checks that `framework_live_evaluator` can run on measured resources.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PropertyCheck {
    KeyVaultPrivateNetwork,
    KeyVaultPurgeProtection,
    KeyVaultSoftDelete,
    KeyVaultRbac,
    KeyVaultDiagnostics,
    RegistryAnonymousPull,
    RegistryZoneRedundancy,
    RegistryAdminUser,
    RegistryPrivateNetwork,
    AksAvailabilityZones,
    AksAutoscaling,
    AksSystemPoolCount,
    AksUserPoolCount,
    AksNoPublicIp,
    AksEphemeralOsDisk,
    AksHostEncryption,
    PostgresHighAvailability,
    PostgresGeoBackup,
    PostgresBackupRetention,
    PostgresPrivateNetwork,
    PostgresEntraAuth,
    StorageHttpsAndTls,
    StoragePublicNetwork,
    StorageRedundancy,
    StorageEncryption,
    LoadBalancerStandardSku,
    LoadBalancerHealthProbe,
    PublicIpStandardSku,
    VnetDdosProtection,
    NsgManagementPorts,
    VmBootDiagnostics,
    VmTrustedLaunch,
    DiskNetworkAccess,
    ContainerAppReplicas,
    FunctionHttpsOnly,
    LogWorkspaceRetention,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Target {
    KeyVault,
    Registry,
    Aks,
    Postgres,
    Storage,
    LoadBalancer,
    PublicIp,
    Vnet,
    Nsg,
    Vm,
    Disk,
    ContainerApp,
    FunctionApp,
    LogWorkspace,
}

const AREA_PREFIX: &str = "azure-resources.";

fn target_from_area(area: &str, title: &str) -> Option<Target> {
    Some(match area {
        "keyvault.vaults" => Target::KeyVault,
        "containerregistry.registries" => Target::Registry,
        "containerservice.managedclusters" => Target::Aks,
        "compute.virtualmachinescalesets"
            if contains_word_token(title, "aks") && contains_word_token(title, "node pools") =>
        {
            Target::Aks
        }
        "dbforpostgresql.flexibleservers" => Target::Postgres,
        "storage.storageaccounts" => Target::Storage,
        "network.loadbalancers" => Target::LoadBalancer,
        "network.publicipaddresses" => Target::PublicIp,
        "network.virtualnetworks" => Target::Vnet,
        "network.networksecuritygroups" => Target::Nsg,
        "compute.virtualmachines" => Target::Vm,
        "compute.disks" => Target::Disk,
        "app.containerapps" => Target::ContainerApp,
        "web.sites" if contains_word_token(title, "function app") => Target::FunctionApp,
        "operationalinsights.workspaces" => Target::LogWorkspace,
        _ => return None,
    })
}

/// Returns the single service a title names. Two or more services make the target ambiguous.
fn target_from_title(title: &str) -> Option<Target> {
    const NAMES: &[(Target, &[&str])] = &[
        (Target::KeyVault, &["key vault", "key vaults", "keyvault"]),
        (
            Target::Registry,
            &["container registry", "container registries", "acr"],
        ),
        (
            Target::Aks,
            &["kubernetes", "aks", "nodepool", "node pool", "node pools"],
        ),
        (Target::Postgres, &["postgresql", "postgres"]),
        (Target::Storage, &["storage account", "storage accounts"]),
        (Target::LoadBalancer, &["load balancer", "load balancers"]),
        (
            Target::PublicIp,
            &["public ip addresses", "public ip address"],
        ),
        (
            Target::Vnet,
            &["virtual network", "virtual networks", "vnet", "vnets"],
        ),
        (
            Target::Nsg,
            &[
                "network security group",
                "network security groups",
                "nsg",
                "nsgs",
            ],
        ),
        (
            Target::Vm,
            &["virtual machine", "virtual machines", "vm", "vms"],
        ),
        (Target::Disk, &["managed disk", "managed disks"]),
        (Target::ContainerApp, &["container app", "container apps"]),
        (
            Target::FunctionApp,
            &["function app", "function apps", "azure functions"],
        ),
        (Target::LogWorkspace, &["log analytics"]),
    ];
    // Services the live evaluator cannot measure. Naming one means the control is about it.
    const UNMEASURED: &[&str] = &[
        "firewall",
        "bastion",
        "vpn",
        "application gateway",
        "api management",
        "recovery services",
        "domain controllers",
        "dns servers",
        "batch",
        "vmss",
        "scale set",
        "scale sets",
        "sap",
        "oracle",
    ];
    if UNMEASURED.iter().any(|w| contains_word_token(title, w)) {
        return None;
    }
    let mut found = NAMES
        .iter()
        .filter(|(_, words)| words.iter().any(|w| contains_word_token(title, w)))
        .map(|(target, _)| *target);
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// Picks the live check that measures exactly what the control asks, or `None`.
pub(super) fn select_property_check(area: &str, title: &str) -> Option<PropertyCheck> {
    let area = area.trim().to_ascii_lowercase();
    let title = title.trim().to_ascii_lowercase();
    let target = match area.strip_prefix(AREA_PREFIX) {
        Some(resource_type) => target_from_area(resource_type, &title)?,
        None => target_from_title(&title)?,
    };
    let any = |words: &[&str]| words.iter().any(|w| contains_word_token(&title, w));
    let zones = any(&[
        "availability zone",
        "availability zones",
        "zone redundancy",
        "zone redundant",
        "zone-redundant",
    ]);
    let private = any(&["private endpoint", "private endpoints", "public network"]);
    // The control is about operating, monitoring or sizing something, not about the property.
    if any(&[
        "monitor",
        "metrics",
        "lock",
        "locks",
        "quota",
        "subnet",
        "persistent volumes",
        "alert",
        "alerts",
    ]) {
        return None;
    }
    use PropertyCheck as P;
    match target {
        Target::KeyVault if private => Some(P::KeyVaultPrivateNetwork),
        Target::KeyVault if any(&["purge protection"]) => Some(P::KeyVaultPurgeProtection),
        Target::KeyVault if any(&["soft delete", "soft-delete"]) => Some(P::KeyVaultSoftDelete),
        Target::KeyVault if any(&["rbac"]) => Some(P::KeyVaultRbac),
        Target::KeyVault if any(&["diagnostic logs", "diagnostic settings"]) => {
            Some(P::KeyVaultDiagnostics)
        }
        Target::Registry if any(&["anonymous pull"]) => Some(P::RegistryAnonymousPull),
        Target::Registry if zones => Some(P::RegistryZoneRedundancy),
        Target::Registry if any(&["admin user", "admin account"]) => Some(P::RegistryAdminUser),
        Target::Registry if private => Some(P::RegistryPrivateNetwork),
        Target::Aks if any(&["ephemeral"]) => Some(P::AksEphemeralOsDisk),
        Target::Aks if zones => Some(P::AksAvailabilityZones),
        Target::Aks if any(&["auto-scaler", "autoscaler"]) => Some(P::AksAutoscaling),
        Target::Aks if any(&["system nodepool count", "system node pool count"]) => {
            Some(P::AksSystemPoolCount)
        }
        Target::Aks if any(&["user nodepool count", "user node pool count"]) => {
            Some(P::AksUserPoolCount)
        }
        Target::Aks if any(&["public ip", "public ips"]) => Some(P::AksNoPublicIp),
        Target::Aks if any(&["encryption at host", "host encryption"]) => {
            Some(P::AksHostEncryption)
        }
        Target::Postgres if any(&["geo redundant backup", "geo-redundant backup"]) => {
            Some(P::PostgresGeoBackup)
        }
        Target::Postgres if zones || any(&["high availability"]) => {
            Some(P::PostgresHighAvailability)
        }
        Target::Postgres if any(&["backup retention"]) => Some(P::PostgresBackupRetention),
        Target::Postgres if private => Some(P::PostgresPrivateNetwork),
        Target::Postgres if any(&["entra", "active directory"]) => Some(P::PostgresEntraAuth),
        Target::Storage if any(&["https", "tls"]) => Some(P::StorageHttpsAndTls),
        Target::Storage if private || any(&["public access"]) => Some(P::StoragePublicNetwork),
        Target::Storage if zones || any(&["region redundant", "geo-redundant"]) => {
            Some(P::StorageRedundancy)
        }
        Target::Storage if any(&["encryption at rest"]) => Some(P::StorageEncryption),
        Target::LoadBalancer if !zones && any(&["standard load balancer sku", "standard sku"]) => {
            Some(P::LoadBalancerStandardSku)
        }
        Target::LoadBalancer if any(&["health probe", "health probes"]) => {
            Some(P::LoadBalancerHealthProbe)
        }
        Target::PublicIp if !zones && any(&["standard sku"]) => Some(P::PublicIpStandardSku),
        Target::Vnet if any(&["ddos"]) => Some(P::VnetDdosProtection),
        Target::Nsg if any(&["inbound"]) && any(&["ssh", "rdp", "management ports"]) => {
            Some(P::NsgManagementPorts)
        }
        Target::Vm if any(&["boot diagnostics"]) => Some(P::VmBootDiagnostics),
        Target::Vm if any(&["trusted launch"]) => Some(P::VmTrustedLaunch),
        Target::Disk if any(&["public access", "public network"]) => Some(P::DiskNetworkAccess),
        Target::ContainerApp if any(&["minimum replicas", "minimum replica count"]) => {
            Some(P::ContainerAppReplicas)
        }
        Target::FunctionApp if any(&["https"]) => Some(P::FunctionHttpsOnly),
        Target::LogWorkspace if any(&["retention"]) => Some(P::LogWorkspaceRetention),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::Path;

    fn wara_controls() -> Vec<(String, String)> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../rule-catalog/collected/wara-aprl/azure-wara.json");
        let doc: Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("WARA catalogue"))
                .expect("WARA catalogue JSON");
        doc["areas"]
            .as_array()
            .expect("areas")
            .iter()
            .flat_map(|area| {
                let id = area["id"].as_str().unwrap_or("").to_string();
                area["controls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(move |c| (id.clone(), c["title"].as_str().unwrap_or("").to_string()))
            })
            .collect()
    }

    #[test]
    fn only_controls_a_live_check_really_answers_are_evaluated_in_the_wara_catalogue() {
        let picked: Vec<(String, PropertyCheck)> = wara_controls()
            .into_iter()
            .filter_map(|(area, title)| select_property_check(&area, &title).map(|c| (title, c)))
            .collect();
        use PropertyCheck as P;
        let expected = [
            (
                "Use Ephemeral OS Disks for AKS VMSS Node Pools",
                P::AksEphemeralOsDisk,
            ),
            ("Disable anonymous pull access", P::RegistryAnonymousPull),
            ("Enable zone redundancy", P::RegistryZoneRedundancy),
            ("Configure user nodepool count", P::AksUserPoolCount),
            (
                "Deploy AKS cluster across availability zones",
                P::AksAvailabilityZones,
            ),
            ("Configure system nodepool count", P::AksSystemPoolCount),
            (
                "Enable the cluster auto-scaler on an existing cluster",
                P::AksAutoscaling,
            ),
            (
                "Configure geo redundant backup storage",
                P::PostgresGeoBackup,
            ),
            (
                "Enable HA with zone redundancy",
                P::PostgresHighAvailability,
            ),
            (
                "Private endpoint should be configured for Key Vault",
                P::KeyVaultPrivateNetwork,
            ),
            (
                "Key vaults should have soft delete enabled",
                P::KeyVaultSoftDelete,
            ),
            (
                "Diagnostic logs in Key Vault should be enabled",
                P::KeyVaultDiagnostics,
            ),
            (
                "Key vaults should have purge protection enabled",
                P::KeyVaultPurgeProtection,
            ),
            ("Use Standard Load Balancer SKU", P::LoadBalancerStandardSku),
            (
                "Upgrade Basic SKU public IP addresses to Standard SKU",
                P::PublicIpStandardSku,
            ),
            (
                "Shield public endpoints in Azure VNets with Azure DDoS Standard Protection Plans",
                P::VnetDdosProtection,
            ),
            (
                "Ensure that storage accounts are zone or region redundant",
                P::StorageRedundancy,
            ),
        ];
        for (title, check) in expected {
            assert!(
                picked.contains(&(title.to_string(), check)),
                "missing {title} -> {check:?}"
            );
        }
        assert_eq!(
            picked.len(),
            expected.len(),
            "unexpected checks: {picked:#?}"
        );
    }

    #[test]
    fn a_title_without_a_catalogue_type_needs_one_named_service() {
        // "across" must never read as "acr".
        for title in [
            "Have you distributed the application globally across multiple Azure regions and availability zones?",
            "Deploy two or more DNS servers across availability zones in each region with AVD session hosts.",
            "Implement Oracle Data Guard replication across availability zones",
            "Use Azure Firewall with availability zones for the storage account",
            "Our NSG strategy to protect traffic across subnets",
        ] {
            assert_eq!(select_property_check("reliability", title), None, "{title}");
        }
        assert_eq!(
            select_property_check("Medium", "Enable ACR zone redundancy"),
            Some(PropertyCheck::RegistryZoneRedundancy)
        );
        assert_eq!(
            select_property_check("Medium", "Block inbound SSH and RDP in every NSG"),
            Some(PropertyCheck::NsgManagementPorts)
        );
    }
}
