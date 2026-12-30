// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Canonical Microsoft Cloud Adoption Framework (CAF) Azure resource naming engine.
//!
//! Single source of truth for Azure resource abbreviations, reviewed Azure public-region
//! short tokens, Azure character/length constraints, deterministic length-safe builders,
//! and static compliance validation across Terraform, deployment CLI, and runtime code.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use crate::digest::sha256_hex_raw;

/// Azure mandatory subnet names whose literal identifiers are fixed by the platform.
pub const AZURE_MANDATORY_SUBNET_NAMES: &[&str] = &[
    "AzureBastionSubnet",
    "GatewaySubnet",
    "AzureFirewallSubnet",
    "AzureFirewallManagementSubnet",
    "RouteServerSubnet",
];

/// Supported Azure resource kinds mapped to official Microsoft CAF abbreviations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CafResourceKind {
    ResourceGroup,
    UserAssignedIdentity,
    ContainerAppsEnvironment,
    ContainerApp,
    ContainerAppJob,
    AksCluster,
    ContainerRegistry,
    StorageAccount,
    KeyVault,
    PostgreSqlFlexibleServer,
    MySqlFlexibleServer,
    CosmosDbNoSql,
    EventHubsNamespace,
    EventGridSystemTopic,
    EventGridEventSubscription,
    EventGridTopic,
    ServiceBusNamespace,
    ServiceBusQueue,
    VirtualNetwork,
    Subnet,
    NetworkSecurityGroup,
    NetworkInterface,
    PublicIp,
    NatGateway,
    BastionHost,
    PrivateEndpoint,
    PrivateLinkService,
    RouteTable,
    AzureFirewall,
    FirewallPolicy,
    VirtualNetworkPeering,
    VirtualMachine,
    VirtualMachineScaleSet,
    ManagedDiskOs,
    ManagedDiskData,
    LogAnalyticsWorkspace,
    ApplicationInsights,
    MonitorActionGroup,
    MonitorAlertRule,
    DataCollectionRule,
    StaticWebApp,
    AppServicePlan,
    FunctionApp,
    AzureBot,
    ApiManagement,
    FrontDoorProfile,
    FrontDoorEndpoint,
    FrontDoorWafPolicy,
    AzureOpenAi,
    AiFoundryAccount,
    AiServicesAccount,
    DocumentIntelligence,
    AiFoundryProject,
    CommunicationService,
    EmailCommunicationService,
    ConsumptionBudget,
}

/// Naming rules for one Azure resource kind under Microsoft CAF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CafNamingSpec {
    pub kind: CafResourceKind,
    pub canonical_prefix: &'static str,
    pub accepted_prefixes: &'static [&'static str],
    pub min_len: usize,
    pub max_len: usize,
    pub allow_hyphens: bool,
    pub lowercase_only: bool,
    pub no_consecutive_hyphens: bool,
    pub provider_namespace: &'static str,
}

/// Returns the Microsoft CAF naming specification for a given Azure resource kind.
#[must_use]
pub const fn caf_spec(kind: CafResourceKind) -> CafNamingSpec {
    match kind {
        CafResourceKind::ResourceGroup => CafNamingSpec {
            kind,
            canonical_prefix: "rg-",
            accepted_prefixes: &["rg-"],
            min_len: 1,
            max_len: 90,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Resources/resourceGroups",
        },
        CafResourceKind::UserAssignedIdentity => CafNamingSpec {
            kind,
            canonical_prefix: "id-",
            accepted_prefixes: &["id-"],
            min_len: 3,
            max_len: 128,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.ManagedIdentity/userAssignedIdentities",
        },
        CafResourceKind::ContainerAppsEnvironment => CafNamingSpec {
            kind,
            canonical_prefix: "cae-",
            accepted_prefixes: &["cae-"],
            min_len: 2,
            max_len: 32,
            allow_hyphens: true,
            lowercase_only: true,
            no_consecutive_hyphens: true,
            provider_namespace: "Microsoft.App/managedEnvironments",
        },
        CafResourceKind::ContainerApp => CafNamingSpec {
            kind,
            canonical_prefix: "ca-",
            accepted_prefixes: &["ca-"],
            min_len: 2,
            max_len: 32,
            allow_hyphens: true,
            lowercase_only: true,
            no_consecutive_hyphens: true,
            provider_namespace: "Microsoft.App/containerApps",
        },
        CafResourceKind::ContainerAppJob => CafNamingSpec {
            kind,
            canonical_prefix: "caj-",
            accepted_prefixes: &["caj-"],
            min_len: 2,
            max_len: 32,
            allow_hyphens: true,
            lowercase_only: true,
            no_consecutive_hyphens: true,
            provider_namespace: "Microsoft.App/jobs",
        },
        CafResourceKind::AksCluster => CafNamingSpec {
            kind,
            canonical_prefix: "aks-",
            accepted_prefixes: &["aks-"],
            min_len: 1,
            max_len: 63,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.ContainerService/managedClusters",
        },
        CafResourceKind::ContainerRegistry => CafNamingSpec {
            kind,
            canonical_prefix: "cr",
            accepted_prefixes: &["cr"],
            min_len: 5,
            max_len: 50,
            allow_hyphens: false,
            lowercase_only: true,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.ContainerRegistry/registries",
        },
        CafResourceKind::StorageAccount => CafNamingSpec {
            kind,
            canonical_prefix: "st",
            accepted_prefixes: &["st"],
            min_len: 3,
            max_len: 24,
            allow_hyphens: false,
            lowercase_only: true,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Storage/storageAccounts",
        },
        CafResourceKind::KeyVault => CafNamingSpec {
            kind,
            canonical_prefix: "kv-",
            accepted_prefixes: &["kv-"],
            min_len: 3,
            max_len: 24,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: true,
            provider_namespace: "Microsoft.KeyVault/vaults",
        },
        CafResourceKind::PostgreSqlFlexibleServer => CafNamingSpec {
            kind,
            canonical_prefix: "psql-",
            accepted_prefixes: &["psql-", "pgsql-"],
            min_len: 3,
            max_len: 63,
            allow_hyphens: true,
            lowercase_only: true,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.DBforPostgreSQL/flexibleServers",
        },
        CafResourceKind::MySqlFlexibleServer => CafNamingSpec {
            kind,
            canonical_prefix: "mysql-",
            accepted_prefixes: &["mysql-"],
            min_len: 3,
            max_len: 63,
            allow_hyphens: true,
            lowercase_only: true,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.DBforMySQL/flexibleServers",
        },
        CafResourceKind::CosmosDbNoSql => CafNamingSpec {
            kind,
            canonical_prefix: "cosno-",
            accepted_prefixes: &["cosno-"],
            min_len: 3,
            max_len: 44,
            allow_hyphens: true,
            lowercase_only: true,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.DocumentDB/databaseAccounts",
        },
        CafResourceKind::EventHubsNamespace => CafNamingSpec {
            kind,
            canonical_prefix: "evhns-",
            accepted_prefixes: &["evhns-"],
            min_len: 6,
            max_len: 50,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.EventHub/namespaces",
        },
        CafResourceKind::EventGridSystemTopic => CafNamingSpec {
            kind,
            canonical_prefix: "egst-",
            accepted_prefixes: &["egst-"],
            min_len: 3,
            max_len: 50,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.EventGrid/systemTopics",
        },
        CafResourceKind::EventGridEventSubscription => CafNamingSpec {
            kind,
            canonical_prefix: "evgs-",
            accepted_prefixes: &["evgs-"],
            min_len: 3,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.EventGrid/eventSubscriptions",
        },
        CafResourceKind::EventGridTopic => CafNamingSpec {
            kind,
            canonical_prefix: "evgt-",
            accepted_prefixes: &["evgt-"],
            min_len: 3,
            max_len: 50,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.EventGrid/topics",
        },
        CafResourceKind::ServiceBusNamespace => CafNamingSpec {
            kind,
            canonical_prefix: "sbns-",
            accepted_prefixes: &["sbns-"],
            min_len: 6,
            max_len: 50,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.ServiceBus/namespaces",
        },
        CafResourceKind::ServiceBusQueue => CafNamingSpec {
            kind,
            canonical_prefix: "sbq-",
            accepted_prefixes: &["sbq-"],
            min_len: 1,
            max_len: 260,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.ServiceBus/namespaces/queues",
        },
        CafResourceKind::VirtualNetwork => CafNamingSpec {
            kind,
            canonical_prefix: "vnet-",
            accepted_prefixes: &["vnet-"],
            min_len: 2,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/virtualNetworks",
        },
        CafResourceKind::Subnet => CafNamingSpec {
            kind,
            canonical_prefix: "snet-",
            accepted_prefixes: &["snet-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/virtualNetworks/subnets",
        },
        CafResourceKind::NetworkSecurityGroup => CafNamingSpec {
            kind,
            canonical_prefix: "nsg-",
            accepted_prefixes: &["nsg-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/networkSecurityGroups",
        },
        CafResourceKind::NetworkInterface => CafNamingSpec {
            kind,
            canonical_prefix: "nic-",
            accepted_prefixes: &["nic-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/networkInterfaces",
        },
        CafResourceKind::PublicIp => CafNamingSpec {
            kind,
            canonical_prefix: "pip-",
            accepted_prefixes: &["pip-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/publicIPAddresses",
        },
        CafResourceKind::NatGateway => CafNamingSpec {
            kind,
            canonical_prefix: "ng-",
            accepted_prefixes: &["ng-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/natGateways",
        },
        CafResourceKind::BastionHost => CafNamingSpec {
            kind,
            canonical_prefix: "bas-",
            accepted_prefixes: &["bas-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/bastionHosts",
        },
        CafResourceKind::PrivateEndpoint => CafNamingSpec {
            kind,
            canonical_prefix: "pep-",
            accepted_prefixes: &["pep-"],
            min_len: 2,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/privateEndpoints",
        },
        CafResourceKind::PrivateLinkService => CafNamingSpec {
            kind,
            canonical_prefix: "pl-",
            accepted_prefixes: &["pl-"],
            min_len: 2,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/privateLinkServices",
        },
        CafResourceKind::RouteTable => CafNamingSpec {
            kind,
            canonical_prefix: "rt-",
            accepted_prefixes: &["rt-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/routeTables",
        },
        CafResourceKind::AzureFirewall => CafNamingSpec {
            kind,
            canonical_prefix: "afw-",
            accepted_prefixes: &["afw-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/azureFirewalls",
        },
        CafResourceKind::FirewallPolicy => CafNamingSpec {
            kind,
            canonical_prefix: "afwp-",
            accepted_prefixes: &["afwp-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/firewallPolicies",
        },
        CafResourceKind::VirtualNetworkPeering => CafNamingSpec {
            kind,
            canonical_prefix: "peer-",
            accepted_prefixes: &["peer-"],
            min_len: 2,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/virtualNetworks/virtualNetworkPeerings",
        },
        CafResourceKind::VirtualMachine => CafNamingSpec {
            kind,
            canonical_prefix: "vm-",
            accepted_prefixes: &["vm-", "vm"],
            min_len: 1,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Compute/virtualMachines",
        },
        CafResourceKind::VirtualMachineScaleSet => CafNamingSpec {
            kind,
            canonical_prefix: "vmss-",
            accepted_prefixes: &["vmss-"],
            min_len: 1,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Compute/virtualMachineScaleSets",
        },
        CafResourceKind::ManagedDiskOs => CafNamingSpec {
            kind,
            canonical_prefix: "osdisk-",
            accepted_prefixes: &["osdisk-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Compute/disks",
        },
        CafResourceKind::ManagedDiskData => CafNamingSpec {
            kind,
            canonical_prefix: "disk-",
            accepted_prefixes: &["disk-"],
            min_len: 1,
            max_len: 80,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Compute/disks",
        },
        CafResourceKind::LogAnalyticsWorkspace => CafNamingSpec {
            kind,
            canonical_prefix: "log-",
            accepted_prefixes: &["log-"],
            min_len: 4,
            max_len: 63,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.OperationalInsights/workspaces",
        },
        CafResourceKind::ApplicationInsights => CafNamingSpec {
            kind,
            canonical_prefix: "appi-",
            accepted_prefixes: &["appi-"],
            min_len: 1,
            max_len: 260,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Insights/components",
        },
        CafResourceKind::MonitorActionGroup => CafNamingSpec {
            kind,
            canonical_prefix: "ag-",
            accepted_prefixes: &["ag-"],
            min_len: 1,
            max_len: 260,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Insights/actionGroups",
        },
        CafResourceKind::MonitorAlertRule => CafNamingSpec {
            kind,
            canonical_prefix: "alert-",
            accepted_prefixes: &["alert-", "al-"],
            min_len: 1,
            max_len: 260,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Insights/metricAlerts",
        },
        CafResourceKind::DataCollectionRule => CafNamingSpec {
            kind,
            canonical_prefix: "dcr-",
            accepted_prefixes: &["dcr-"],
            min_len: 1,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Insights/dataCollectionRules",
        },
        CafResourceKind::StaticWebApp => CafNamingSpec {
            kind,
            canonical_prefix: "stapp-",
            accepted_prefixes: &["stapp-"],
            min_len: 2,
            max_len: 40,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Web/staticSites",
        },
        CafResourceKind::AppServicePlan => CafNamingSpec {
            kind,
            canonical_prefix: "asp-",
            accepted_prefixes: &["asp-"],
            min_len: 1,
            max_len: 60,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Web/serverFarms",
        },
        CafResourceKind::FunctionApp => CafNamingSpec {
            kind,
            canonical_prefix: "func-",
            accepted_prefixes: &["func-"],
            min_len: 2,
            max_len: 60,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Web/sites",
        },
        CafResourceKind::AzureBot => CafNamingSpec {
            kind,
            canonical_prefix: "bot-",
            accepted_prefixes: &["bot-"],
            min_len: 2,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.BotService/botServices",
        },
        CafResourceKind::ApiManagement => CafNamingSpec {
            kind,
            canonical_prefix: "apim-",
            accepted_prefixes: &["apim-"],
            min_len: 1,
            max_len: 50,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.ApiManagement/service",
        },
        CafResourceKind::FrontDoorProfile => CafNamingSpec {
            kind,
            canonical_prefix: "afd-",
            accepted_prefixes: &["afd-"],
            min_len: 1,
            max_len: 260,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Cdn/profiles",
        },
        CafResourceKind::FrontDoorEndpoint => CafNamingSpec {
            kind,
            canonical_prefix: "fde-",
            accepted_prefixes: &["fde-"],
            min_len: 2,
            max_len: 46,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Cdn/profiles/afdEndpoints",
        },
        CafResourceKind::FrontDoorWafPolicy => CafNamingSpec {
            kind,
            canonical_prefix: "fdfp",
            accepted_prefixes: &["fdfp", "waf"],
            min_len: 1,
            max_len: 128,
            allow_hyphens: false,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Network/frontdoorWebApplicationFirewallPolicies",
        },
        CafResourceKind::AzureOpenAi => CafNamingSpec {
            kind,
            canonical_prefix: "oai-",
            accepted_prefixes: &["oai-"],
            min_len: 2,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.CognitiveServices/accounts",
        },
        CafResourceKind::AiFoundryAccount => CafNamingSpec {
            kind,
            canonical_prefix: "aif-",
            accepted_prefixes: &["aif-"],
            min_len: 2,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.CognitiveServices/accounts",
        },
        CafResourceKind::AiServicesAccount => CafNamingSpec {
            kind,
            canonical_prefix: "ais-",
            accepted_prefixes: &["ais-"],
            min_len: 2,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.CognitiveServices/accounts",
        },
        CafResourceKind::DocumentIntelligence => CafNamingSpec {
            kind,
            canonical_prefix: "di-",
            accepted_prefixes: &["di-"],
            min_len: 2,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.CognitiveServices/accounts",
        },
        CafResourceKind::AiFoundryProject => CafNamingSpec {
            kind,
            canonical_prefix: "proj-",
            accepted_prefixes: &["proj-"],
            min_len: 2,
            max_len: 64,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.CognitiveServices/accounts/projects",
        },
        CafResourceKind::CommunicationService => CafNamingSpec {
            kind,
            canonical_prefix: "acs-",
            accepted_prefixes: &["acs-"],
            min_len: 1,
            max_len: 63,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Communication/communicationServices",
        },
        CafResourceKind::EmailCommunicationService => CafNamingSpec {
            kind,
            canonical_prefix: "ecs-",
            accepted_prefixes: &["ecs-", "acs-"],
            min_len: 1,
            max_len: 63,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Communication/emailServices",
        },
        CafResourceKind::ConsumptionBudget => CafNamingSpec {
            kind,
            canonical_prefix: "budget-",
            accepted_prefixes: &["budget-"],
            min_len: 1,
            max_len: 63,
            allow_hyphens: true,
            lowercase_only: false,
            no_consecutive_hyphens: false,
            provider_namespace: "Microsoft.Consumption/budgets",
        },
    }
}

/// Maps a Terraform `azurerm_*` resource type to its canonical Microsoft CAF kind.
#[must_use]
pub fn caf_kind_for_terraform_type(tf_type: &str) -> Option<CafResourceKind> {
    match tf_type.trim() {
        "azurerm_resource_group" => Some(CafResourceKind::ResourceGroup),
        "azurerm_user_assigned_identity" => Some(CafResourceKind::UserAssignedIdentity),
        "azurerm_container_app_environment" => Some(CafResourceKind::ContainerAppsEnvironment),
        "azurerm_container_app" => Some(CafResourceKind::ContainerApp),
        "azurerm_container_app_job" => Some(CafResourceKind::ContainerAppJob),
        "azurerm_kubernetes_cluster" => Some(CafResourceKind::AksCluster),
        "azurerm_container_registry" => Some(CafResourceKind::ContainerRegistry),
        "azurerm_storage_account" => Some(CafResourceKind::StorageAccount),
        "azurerm_key_vault" => Some(CafResourceKind::KeyVault),
        "azurerm_postgresql_flexible_server" => Some(CafResourceKind::PostgreSqlFlexibleServer),
        "azurerm_mysql_flexible_server" => Some(CafResourceKind::MySqlFlexibleServer),
        "azurerm_cosmosdb_account" => Some(CafResourceKind::CosmosDbNoSql),
        "azurerm_eventhub_namespace" => Some(CafResourceKind::EventHubsNamespace),
        "azurerm_eventgrid_system_topic" => Some(CafResourceKind::EventGridSystemTopic),
        "azurerm_eventgrid_system_topic_event_subscription"
        | "azurerm_eventgrid_event_subscription" => Some(CafResourceKind::EventGridEventSubscription),
        "azurerm_eventgrid_topic" => Some(CafResourceKind::EventGridTopic),
        "azurerm_servicebus_namespace" => Some(CafResourceKind::ServiceBusNamespace),
        "azurerm_virtual_network" => Some(CafResourceKind::VirtualNetwork),
        "azurerm_subnet" => Some(CafResourceKind::Subnet),
        "azurerm_network_security_group" => Some(CafResourceKind::NetworkSecurityGroup),
        "azurerm_network_interface" => Some(CafResourceKind::NetworkInterface),
        "azurerm_public_ip" => Some(CafResourceKind::PublicIp),
        "azurerm_nat_gateway" => Some(CafResourceKind::NatGateway),
        "azurerm_bastion_host" => Some(CafResourceKind::BastionHost),
        "azurerm_private_endpoint" => Some(CafResourceKind::PrivateEndpoint),
        "azurerm_private_link_service" => Some(CafResourceKind::PrivateLinkService),
        "azurerm_route_table" => Some(CafResourceKind::RouteTable),
        "azurerm_firewall" => Some(CafResourceKind::AzureFirewall),
        "azurerm_firewall_policy" => Some(CafResourceKind::FirewallPolicy),
        "azurerm_virtual_network_peering" => Some(CafResourceKind::VirtualNetworkPeering),
        "azurerm_linux_virtual_machine" | "azurerm_windows_virtual_machine" => {
            Some(CafResourceKind::VirtualMachine)
        }
        "azurerm_linux_virtual_machine_scale_set"
        | "azurerm_windows_virtual_machine_scale_set" => {
            Some(CafResourceKind::VirtualMachineScaleSet)
        }
        "azurerm_managed_disk" => Some(CafResourceKind::ManagedDiskData),
        "azurerm_log_analytics_workspace" => Some(CafResourceKind::LogAnalyticsWorkspace),
        "azurerm_application_insights" => Some(CafResourceKind::ApplicationInsights),
        "azurerm_monitor_action_group" => Some(CafResourceKind::MonitorActionGroup),
        "azurerm_monitor_metric_alert"
        | "azurerm_monitor_scheduled_query_rules_alert_v2" => {
            Some(CafResourceKind::MonitorAlertRule)
        }
        "azurerm_monitor_data_collection_rule" => Some(CafResourceKind::DataCollectionRule),
        "azurerm_static_web_app" => Some(CafResourceKind::StaticWebApp),
        "azurerm_service_plan" => Some(CafResourceKind::AppServicePlan),
        "azurerm_function_app_flex_consumption"
        | "azurerm_linux_function_app"
        | "azurerm_windows_function_app" => Some(CafResourceKind::FunctionApp),
        "azurerm_bot_service_azure_bot" => Some(CafResourceKind::AzureBot),
        "azurerm_api_management" => Some(CafResourceKind::ApiManagement),
        "azurerm_cdn_frontdoor_profile" => Some(CafResourceKind::FrontDoorProfile),
        "azurerm_cdn_frontdoor_endpoint" => Some(CafResourceKind::FrontDoorEndpoint),
        "azurerm_cdn_frontdoor_firewall_policy" => Some(CafResourceKind::FrontDoorWafPolicy),
        "azurerm_cognitive_account_project" => Some(CafResourceKind::AiFoundryProject),
        "azurerm_communication_service" => Some(CafResourceKind::CommunicationService),
        "azurerm_email_communication_service" => Some(CafResourceKind::EmailCommunicationService),
        "azurerm_consumption_budget_resource_group" => Some(CafResourceKind::ConsumptionBudget),
        _ => None,
    }
}

/// Reviewed Azure public-region short tokens (never derived by arbitrary truncation).
const REVIEWED_REGION_TOKENS: &[(&str, &str)] = &[
    ("australiaeast", "aue"),
    ("australiacentral", "auc"),
    ("australiacentral2", "auc2"),
    ("australiasoutheast", "ause"),
    ("austriaeast", "ate"),
    ("belgiumcentral", "bec"),
    ("brazilsouth", "brs"),
    ("brazilsoutheast", "brse"),
    ("canadacentral", "cac"),
    ("canadaeast", "cae"),
    ("centralindia", "cin"),
    ("centralus", "cus"),
    ("chilecentral", "clc"),
    ("eastasia", "ea"),
    ("eastus", "eus"),
    ("eastus2", "eus2"),
    ("francecentral", "frc"),
    ("francesouth", "frs"),
    ("germanynorth", "gn"),
    ("germanywestcentral", "gwc"),
    ("indonesiacentral", "idc"),
    ("israelcentral", "ilc"),
    ("italynorth", "itn"),
    ("japaneast", "jpe"),
    ("japanwest", "jpw"),
    ("koreacentral", "krc"),
    ("koreasouth", "krs"),
    ("malaysiawest", "myw"),
    ("mexicocentral", "mxc"),
    ("newzealandnorth", "nzn"),
    ("northcentralus", "ncus"),
    ("northeurope", "neu"),
    ("norwayeast", "nwe"),
    ("norwaywest", "nww"),
    ("polandcentral", "plc"),
    ("qatarcentral", "qac"),
    ("southafricanorth", "san"),
    ("southafricawest", "saw"),
    ("southcentralus", "scus"),
    ("southeastasia", "sea"),
    ("southindia", "sin"),
    ("spaincentral", "spc"),
    ("swedencentral", "swc"),
    ("switzerlandnorth", "swn"),
    ("switzerlandwest", "sww"),
    ("taiwannorth", "twn"),
    ("uaecentral", "uac"),
    ("uaenorth", "uan"),
    ("uksouth", "uks"),
    ("ukwest", "ukw"),
    ("westcentralus", "wcus"),
    ("westeurope", "weu"),
    ("westindia", "win"),
    ("westus", "wus"),
    ("westus2", "wus2"),
    ("westus3", "wus3"),
];

/// Returns the complete reviewed Azure public-region short-token table.
#[must_use]
pub fn reviewed_azure_region_short_names() -> BTreeMap<&'static str, &'static str> {
    REVIEWED_REGION_TOKENS.iter().copied().collect()
}

/// Resolves a reviewed Azure public-region slug to its CAF short token.
/// Fails closed on unknown or empty regions rather than truncating.
pub fn azure_region_short_name(region: &str) -> Result<&'static str, String> {
    let normalized = region.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Err(String::from("Azure region must not be empty"));
    }
    for (slug, token) in REVIEWED_REGION_TOKENS {
        if *slug == normalized {
            return Ok(*token);
        }
    }
    Err(format!(
        "Azure region '{normalized}' is not in the reviewed CAF region token table"
    ))
}

/// Validates a region short token (`[a-z][a-z0-9]{1,7}`).
pub fn validate_region_short_name(token: &str) -> Result<(), String> {
    let t = token.trim();
    if t.len() < 2 || t.len() > 8 {
        return Err(format!(
            "CAF region short token '{t}' must be 2..=8 lowercase alphanumeric characters"
        ));
    }
    let bytes = t.as_bytes();
    if !bytes[0].is_ascii_lowercase() {
        return Err(format!(
            "CAF region short token '{t}' must start with a lowercase ASCII letter"
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    {
        return Err(format!(
            "CAF region short token '{t}' must contain only lowercase ASCII letters and digits"
        ));
    }
    Ok(())
}

/// Validates an Azure resource name against Microsoft CAF conventions and Azure platform rules.
pub fn validate_caf_resource_name(kind: CafResourceKind, name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed != name {
        return Err(format!(
            "Azure resource name for {:?} must be non-empty without leading/trailing whitespace",
            kind
        ));
    }

    if kind == CafResourceKind::Subnet && AZURE_MANDATORY_SUBNET_NAMES.contains(&trimmed) {
        return Ok(());
    }
    if kind == CafResourceKind::DataCollectionRule && trimmed.starts_with("MSCI-") {
        if trimmed.len() <= 64 {
            return Ok(());
        }
        return Err(format!(
            "DataCollectionRule '{trimmed}' exceeds maximum length 64"
        ));
    }

    let spec = caf_spec(kind);
    if trimmed.len() < spec.min_len || trimmed.len() > spec.max_len {
        return Err(format!(
            "{:?} name '{trimmed}' length {} outside allowed range {}..={}",
            kind,
            trimmed.len(),
            spec.min_len,
            spec.max_len
        ));
    }

    let lower = trimmed.to_ascii_lowercase();
    if spec.lowercase_only && trimmed != lower {
        return Err(format!(
            "{:?} name '{trimmed}' must be strictly lowercase",
            kind
        ));
    }

    if !spec.accepted_prefixes.iter().any(|p| lower.starts_with(p)) {
        return Err(format!(
            "{:?} name '{trimmed}' violates Microsoft CAF prefix (expected one of: {})",
            kind,
            spec.accepted_prefixes.join(", ")
        ));
    }

    if !spec.allow_hyphens && trimmed.contains('-') {
        return Err(format!(
            "{:?} name '{trimmed}' must not contain hyphens (alphanumeric only)",
            kind
        ));
    }

    if spec.no_consecutive_hyphens && trimmed.contains("--") {
        return Err(format!(
            "{:?} name '{trimmed}' must not contain consecutive hyphens ('--')",
            kind
        ));
    }

    if kind == CafResourceKind::ResourceGroup {
        if trimmed.ends_with('.') || trimmed.contains("..") {
            return Err(format!(
                "ResourceGroup name '{trimmed}' must not end with '.' or contain '..'"
            ));
        }
        if !trimmed.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '(' | ')')
        }) {
            return Err(format!(
                "ResourceGroup name '{trimmed}' contains invalid Azure characters"
            ));
        }
        return Ok(());
    }

    let allowed_char = |c: char| -> bool {
        if !spec.allow_hyphens {
            c.is_ascii_alphanumeric()
        } else if matches!(
            kind,
            CafResourceKind::VirtualNetwork
                | CafResourceKind::Subnet
                | CafResourceKind::NetworkSecurityGroup
                | CafResourceKind::NetworkInterface
                | CafResourceKind::PublicIp
                | CafResourceKind::NatGateway
                | CafResourceKind::BastionHost
                | CafResourceKind::PrivateEndpoint
                | CafResourceKind::PrivateLinkService
                | CafResourceKind::RouteTable
                | CafResourceKind::AzureFirewall
                | CafResourceKind::FirewallPolicy
                | CafResourceKind::VirtualNetworkPeering
                | CafResourceKind::UserAssignedIdentity
                | CafResourceKind::AksCluster
        ) {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
        } else {
            c.is_ascii_alphanumeric() || c == '-'
        }
    };

    if !trimmed.chars().all(allowed_char) {
        return Err(format!(
            "{:?} name '{trimmed}' contains characters disallowed by Azure",
            kind
        ));
    }

    let first = trimmed.chars().next().unwrap_or('-');
    let last = trimmed.chars().last().unwrap_or('-');
    if !first.is_ascii_alphabetic()
        && matches!(
            kind,
            CafResourceKind::ContainerApp
                | CafResourceKind::ContainerAppsEnvironment
                | CafResourceKind::ContainerAppJob
                | CafResourceKind::KeyVault
                | CafResourceKind::EventHubsNamespace
                | CafResourceKind::ServiceBusNamespace
        )
    {
        return Err(format!(
            "{:?} name '{trimmed}' must start with an ASCII letter",
            kind
        ));
    }
    if last == '-' {
        return Err(format!(
            "{:?} name '{trimmed}' must not end with a hyphen",
            kind
        ));
    }

    Ok(())
}

fn sanitize_token(raw: &str, allow_hyphens: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_hyphen = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_hyphen = false;
        } else if allow_hyphens && matches!(ch, '-' | '_' | ' ' | '.' | '/') && !prev_hyphen && !out.is_empty() {
            out.push('-');
            prev_hyphen = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Deterministically builds and self-validates a Microsoft CAF-compliant Azure resource name.
pub fn build_caf_resource_name(
    kind: CafResourceKind,
    workload: &str,
    component: Option<&str>,
    env: Option<&str>,
    region_short: Option<&str>,
    unique_suffix: Option<&str>,
) -> Result<String, String> {
    let spec = caf_spec(kind);
    let wl = sanitize_token(workload, spec.allow_hyphens);
    if wl.is_empty() {
        return Err(String::from("workload token must not be empty"));
    }

    let mut parts: Vec<String> = vec![wl];
    for opt in [component, env, region_short, unique_suffix] {
        if let Some(raw) = opt {
            let cleaned = sanitize_token(raw, spec.allow_hyphens);
            if !cleaned.is_empty() {
                parts.push(cleaned);
            }
        }
    }

    let candidate = if spec.allow_hyphens {
        format!("{}{}", spec.canonical_prefix, parts.join("-"))
    } else {
        format!("{}{}", spec.canonical_prefix, parts.concat())
    };

    let final_name = if candidate.len() <= spec.max_len {
        candidate
    } else if kind == CafResourceKind::KeyVault {
        let digest = sha256_hex_raw(candidate.as_bytes());
        format!("kv-aip-{}", &digest[..8])
    } else if !spec.allow_hyphens {
        let digest = sha256_hex_raw(candidate.as_bytes());
        let hash_len = 6.min(spec.max_len.saturating_sub(spec.canonical_prefix.len()));
        let keep = spec.max_len.saturating_sub(hash_len);
        let prefix_part: String = candidate.chars().take(keep).collect();
        format!("{prefix_part}{}", &digest[..hash_len])
    } else {
        let digest = sha256_hex_raw(candidate.as_bytes());
        let suffix = &digest[..6];
        let keep = spec.max_len.saturating_sub(suffix.len() + 1);
        let mut head: String = candidate.chars().take(keep).collect();
        while head.ends_with('-') {
            head.pop();
        }
        format!("{head}-{suffix}")
    };

    validate_caf_resource_name(kind, &final_name)?;
    Ok(final_name)
}

/// Normalizes any operator display name into a Microsoft CAF Azure Bot name (`bot-...`).
#[must_use]
pub fn sanitize_caf_bot_name(raw: &str) -> String {
    let body = sanitize_token(raw, true);
    let stripped = body.strip_prefix("bot-").unwrap_or(&body);
    let candidate = if stripped.is_empty() {
        String::from("bot-fdai-ops-teams")
    } else {
        let full = format!("bot-{stripped}");
        if full.len() <= 64 {
            full
        } else {
            let digest = sha256_hex_raw(full.as_bytes());
            let mut head: String = full.chars().take(57).collect();
            while head.ends_with('-') {
                head.pop();
            }
            format!("{head}-{}", &digest[..6])
        }
    };
    if validate_caf_resource_name(CafResourceKind::AzureBot, &candidate).is_ok() {
        candidate
    } else {
        String::from("bot-fdai-ops-teams")
    }
}

/// Computes the deterministic CAF Container Registry name (`cr<workload><env><region><suffix>`).
pub fn planned_container_registry_name(
    workload: &str,
    environment: &str,
    region_short: &str,
    resource_suffix: &str,
) -> Result<String, String> {
    build_caf_resource_name(
        CafResourceKind::ContainerRegistry,
        workload,
        None,
        (!environment.trim().is_empty()).then_some(environment),
        (!region_short.trim().is_empty()).then_some(region_short),
        (!resource_suffix.trim().is_empty()).then_some(resource_suffix),
    )
}

/// Computes the deterministic CAF Key Vault name (`kv-<workload>...` <= 24 chars, or `kv-aip-<8hex>`).
pub fn planned_key_vault_name(
    workload: &str,
    environment: &str,
    region_short: &str,
    resource_suffix: &str,
) -> Result<String, String> {
    build_caf_resource_name(
        CafResourceKind::KeyVault,
        workload,
        None,
        (!environment.trim().is_empty()).then_some(environment),
        (!region_short.trim().is_empty()).then_some(region_short),
        (!resource_suffix.trim().is_empty()).then_some(resource_suffix),
    )
}

/// Computes the deterministic CAF Document Storage account name (`st...<6hex>`, <= 24 chars).
pub fn planned_document_storage_name(
    subscription_id: &str,
    workload: &str,
    environment: &str,
    region_short: &str,
) -> Result<String, String> {
    let sub = subscription_id.trim().to_ascii_lowercase();
    if sub.is_empty() {
        return Err(String::from("subscription_id must not be empty"));
    }
    let env = environment.trim().to_ascii_lowercase();
    let hash_input = format!("{sub}:{env}");
    let digest = sha256_hex_raw(hash_input.as_bytes());
    let suffix = &digest[..6];
    build_caf_resource_name(
        CafResourceKind::StorageAccount,
        workload,
        Some("doc"),
        (!env.is_empty()).then_some(env.as_str()),
        (!region_short.trim().is_empty()).then_some(region_short),
        Some(suffix),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_region_table_resolves_known_and_rejects_unknown() {
        assert_eq!(azure_region_short_name("koreacentral").unwrap(), "krc");
        assert_eq!(azure_region_short_name("WESTUS3").unwrap(), "wus3");
        assert_eq!(azure_region_short_name("australiasoutheast").unwrap(), "ause");
        assert_eq!(azure_region_short_name("southeastasia").unwrap(), "sea");
        assert!(azure_region_short_name("").is_err());
        assert!(azure_region_short_name("unknownmarsregion").is_err());
        assert!(reviewed_azure_region_short_names().len() >= 45);
    }

    #[test]
    fn caf_validator_accepts_canonical_and_rejects_non_caf_names() {
        assert!(validate_caf_resource_name(CafResourceKind::ResourceGroup, "rg-fdai-dev-krc").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::ResourceGroup, "fdai-observability-rg").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::ContainerAppJob, "caj-fdai-pg-migrate").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::ContainerAppJob, "job-fdai-pg-migrate").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::PrivateEndpoint, "pep-fdai-kv-krc").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::PrivateEndpoint, "pe-fdai-kv-krc").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::NatGateway, "ng-fdai-dev-krc").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::NatGateway, "natgw-fdai-dev-krc").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::Subnet, "snet-fdai-aca").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::Subnet, "AzureBastionSubnet").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::Subnet, "apps").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::StorageAccount, "stfdaipgnfs123456").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::StorageAccount, "st-fdai-bad").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::ContainerRegistry, "crfdaidevkrc").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::ContainerRegistry, "cr-fdai-dev").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::ServiceBusNamespace, "sbns-fdai-dev").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::ServiceBusNamespace, "sb-fdai-dev").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::CosmosDbNoSql, "cosno-fdai-dev").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::CosmosDbNoSql, "cosmos-fdai-dev").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::EventGridEventSubscription, "evgs-fdai-realtime").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::EventGridEventSubscription, "fdai-realtime").is_err());

        assert!(validate_caf_resource_name(CafResourceKind::MonitorActionGroup, "ag-fdai-realtime").is_ok());
        assert!(validate_caf_resource_name(CafResourceKind::MonitorActionGroup, "fdai-realtime-ag").is_err());
    }

    #[test]
    fn deterministic_builders_enforce_length_and_hash_fallbacks() {
        let kv_short = planned_key_vault_name("fdai", "dev", "krc", "").unwrap();
        assert_eq!(kv_short, "kv-fdai-dev-krc");
        let kv_long = planned_key_vault_name("fdai", "staging", "ause", "a1b2c3").unwrap();
        assert!(kv_long.starts_with("kv-aip-"));
        assert_eq!(kv_long.len(), 15);
        assert_eq!(
            kv_long,
            planned_key_vault_name("fdai", "staging", "ause", "a1b2c3").unwrap()
        );

        let cr = planned_container_registry_name("fdai", "dev", "krc", "ab12cd").unwrap();
        assert_eq!(cr, "crfdaidevkrcab12cd");

        let st = planned_document_storage_name("00000000-0000-0000-0000-000000000001", "fdai", "staging", "ause").unwrap();
        assert!(st.starts_with("st"));
        assert!(st.len() <= 24);
        assert!(!st.contains('-'));

        let cae = build_caf_resource_name(
            CafResourceKind::ContainerAppsEnvironment,
            "fdai",
            Some("console-very-long-component"),
            Some("staging"),
            Some("ause"),
            Some("abcdef"),
        )
        .unwrap();
        assert!(cae.starts_with("cae-"));
        assert!(cae.len() <= 32);

        assert_eq!(sanitize_caf_bot_name("FDAI Approval Bot"), "bot-fdai-approval-bot");
        assert_eq!(sanitize_caf_bot_name("bot-fdai-ops"), "bot-fdai-ops");
        assert_eq!(sanitize_caf_bot_name("   "), "bot-fdai-ops-teams");
    }

    #[test]
    fn terraform_type_mapping_covers_core_azure_resources() {
        assert_eq!(
            caf_kind_for_terraform_type("azurerm_private_endpoint"),
            Some(CafResourceKind::PrivateEndpoint)
        );
        assert_eq!(
            caf_kind_for_terraform_type("azurerm_container_app_job"),
            Some(CafResourceKind::ContainerAppJob)
        );
        assert_eq!(
            caf_kind_for_terraform_type("azurerm_nat_gateway"),
            Some(CafResourceKind::NatGateway)
        );
        assert_eq!(
            caf_kind_for_terraform_type("azurerm_servicebus_namespace"),
            Some(CafResourceKind::ServiceBusNamespace)
        );
        assert_eq!(
            caf_kind_for_terraform_type("azurerm_cosmosdb_account"),
            Some(CafResourceKind::CosmosDbNoSql)
        );
    }
}
