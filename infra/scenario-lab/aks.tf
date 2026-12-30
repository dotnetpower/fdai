# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

resource "azurerm_role_assignment" "aks_network_contributor" {
  scope                = azurerm_virtual_network.scenario_lab.id
  role_definition_name = "Network Contributor"
  principal_id         = azurerm_user_assigned_identity.aks.principal_id
  principal_type       = "ServicePrincipal"
}

# The disposable demo requires changing local egress to reach its Entra and Azure RBAC protected API.
#trivy:ignore:AVD-AZU-0041
#trivy:ignore:AVD-AZU-0065
resource "azurerm_kubernetes_cluster" "scenario_lab" {
  # checkov:skip=CKV_AZURE_6:Changing local egress requires an authenticated public API without a fixed IP allowlist.
  # checkov:skip=CKV_AZURE_115:The disposable demo uses Entra, Azure RBAC, and disabled local accounts on its public API.
  # checkov:skip=CKV_AZURE_117:CMK-backed node disks add durable key infrastructure to a disposable fault target.
  # checkov:skip=CKV_AZURE_116:The disposable lab validates fault behavior, not Azure Policy admission.
  # checkov:skip=CKV_AZURE_232:A separate tainted system pool would increase the minimum node cost.
  # checkov:skip=CKV_AZURE_168:Thirty pods per node bound the two-node lab and cover the three-replica workload.
  # checkov:skip=CKV_AZURE_170:Paid AKS SLA is not required for an approved disposable test window.
  # checkov:skip=CKV_AZURE_226:Managed OS disks avoid ephemeral-disk SKU coupling in regional labs.
  # checkov:skip=CKV_AZURE_227:Host encryption is subscription-feature and SKU gated; storage encryption remains platform-managed.
  # checkov:skip=CKV_AZURE_172:The lab mounts no Key Vault secrets through the CSI driver.
  # checkov:skip=CKV_AZURE_171:AzureRM 4.x uses automatic_upgrade_channel; this check still reads the retired attribute name.
  name                              = "aks-store-demo"
  location                          = data.azurerm_resource_group.scenario_lab.location
  resource_group_name               = data.azurerm_resource_group.scenario_lab.name
  dns_prefix                        = "aks-store-demo"
  # fdai-ignore: fdai-ql/iac-azure-aks-api-public-no-authorized-ip reason=lab cluster, sign-in needs Entra because local accounts are off
  private_cluster_enabled           = false
  local_account_disabled            = true
  oidc_issuer_enabled               = true
  workload_identity_enabled         = true
  role_based_access_control_enabled = true
  sku_tier                          = "Free"
  support_plan                      = "KubernetesOfficial"
  automatic_upgrade_channel         = "patch"
  node_os_upgrade_channel           = "NodeImage"
  tags                              = local.tags

  default_node_pool {
    name                         = "system"
    vm_size                      = var.aks_node_vm_size
    node_count                   = 2
    vnet_subnet_id               = azurerm_subnet.aks.id
    only_critical_addons_enabled = false
    os_disk_type                 = "Managed"
    os_sku                       = "Ubuntu"
    temporary_name_for_rotation  = "systemtmp"
    max_pods                     = 30
    tags                         = local.tags

    upgrade_settings {
      max_surge = "10%"
    }
  }

  identity {
    type         = "UserAssigned"
    identity_ids = [azurerm_user_assigned_identity.aks.id]
  }

  azure_active_directory_role_based_access_control {
    azure_rbac_enabled = true
    tenant_id          = data.azurerm_client_config.current.tenant_id
  }

  network_profile {
    network_plugin      = "azure"
    network_plugin_mode = "overlay"
    network_policy      = "azure"
    outbound_type       = "userAssignedNATGateway"
    load_balancer_sku   = "standard"
    service_cidr        = "10.43.0.0/24"
    dns_service_ip      = "10.43.0.10"
    pod_cidr            = "10.44.0.0/16"
  }

  oms_agent {
    log_analytics_workspace_id      = module.log_analytics.workspace_id
    msi_auth_for_monitoring_enabled = true
  }

  dynamic "web_app_routing" {
    for_each = var.commerce_enabled ? [1] : []
    content {
      dns_zone_ids = []
    }
  }

  dynamic "monitor_metrics" {
    for_each = var.commerce_enabled ? [1] : []
    content {}
  }

  depends_on = [
    azurerm_role_assignment.aks_network_contributor,
    azurerm_subnet_nat_gateway_association.aks,
  ]
}

resource "azurerm_role_assignment" "runner_aks_credentials" {
  scope                = azurerm_kubernetes_cluster.scenario_lab.id
  role_definition_name = "Azure Kubernetes Service Cluster User Role"
  principal_id         = var.deploy_runner_principal_id
}

resource "azurerm_role_assignment" "runner_aks_admin" {
  scope                = azurerm_kubernetes_cluster.scenario_lab.id
  role_definition_name = "Azure Kubernetes Service RBAC Cluster Admin"
  principal_id         = var.deploy_runner_principal_id
}

resource "azurerm_role_assignment" "operator_aks_credentials" {
  count = local.operator_enabled ? 1 : 0

  scope                = azurerm_kubernetes_cluster.scenario_lab.id
  role_definition_name = "Azure Kubernetes Service Cluster User Role"
  principal_id         = var.operator_access.principal_id
}

resource "azurerm_role_assignment" "operator_aks_admin" {
  count = local.operator_enabled ? 1 : 0

  scope                = azurerm_kubernetes_cluster.scenario_lab.id
  role_definition_name = "Azure Kubernetes Service RBAC Cluster Admin"
  principal_id         = var.operator_access.principal_id
}
