# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

locals {
  tags = merge({
    "fdai:managed"    = "true"
    "fdai:workload"   = "ci"
    "fdai:env"        = "dev"
    "fdai:layer"      = "ci-sccache"
    "fdai:managed-by" = "terraform"
    "fdai:vertical"   = "shared"
  }, var.additional_tags)

  resource_group_name = var.create_resource_group ? azurerm_resource_group.sccache[0].name : data.azurerm_resource_group.existing[0].name
  federated_subjects = {
    "github-main"                     = "repo:${var.github_repository}:ref:refs/heads/main"
    "github-pr"                       = "repo:${var.github_repository}:pull_request"
    "github-env-release-hub-publish"  = "repo:${var.github_repository}:environment:release-hub-publish"
    "github-env-lifecycle-hub-deploy" = "repo:${var.github_repository}:environment:lifecycle-hub-deploy"
  }
}

data "azurerm_resource_group" "existing" {
  count = var.create_resource_group ? 0 : 1
  name  = var.resource_group_name
}

resource "azurerm_resource_group" "sccache" {
  count    = var.create_resource_group ? 1 : 0
  name     = var.resource_group_name
  location = var.location
  tags     = local.tags
}

# Passwordless shared Rust compilation cache for VNet-attached CI & fdai-ci-docker builders.
# Shared key access and public network access are disabled so only short-lived Entra OIDC
# tokens scoped to the `sccache` container over the VNet Private Endpoint can read or write
# compiled crate objects.
#trivy:ignore:AZU-0010
#trivy:ignore:AZU-0012
resource "azurerm_storage_account" "sccache" {
  name                            = var.storage_account_name
  resource_group_name             = local.resource_group_name
  location                        = var.location
  account_tier                    = "Standard"
  account_replication_type        = "LRS"
  account_kind                    = "StorageV2"
  access_tier                     = "Hot"
  min_tls_version                 = "TLS1_2"
  https_traffic_only_enabled      = true
  allow_nested_items_to_be_public = false
  shared_access_key_enabled       = false
  default_to_oauth_authentication = true
  public_network_access_enabled   = false
  tags                            = local.tags

  blob_properties {
    delete_retention_policy {
      days = 1
    }
  }
}

resource "azurerm_storage_container" "sccache" {
  name                  = var.container_name
  storage_account_id    = azurerm_storage_account.sccache.id
  container_access_type = "private"
}

resource "azurerm_storage_management_policy" "sccache_ttl" {
  storage_account_id = azurerm_storage_account.sccache.id

  rule {
    name    = "expire-sccache-objects"
    enabled = true
    filters {
      blob_types   = ["blockBlob"]
      prefix_match = ["${var.container_name}/"]
    }
    actions {
      base_blob {
        delete_after_days_since_modification_greater_than = var.retention_days
      }
    }
  }
}

resource "azurerm_user_assigned_identity" "sccache" {
  name                = var.uami_name
  resource_group_name = local.resource_group_name
  location            = var.location
  tags                = local.tags
}

resource "azurerm_federated_identity_credential" "github" {
  for_each            = local.federated_subjects
  name                = each.key
  resource_group_name = local.resource_group_name
  parent_id           = azurerm_user_assigned_identity.sccache.id
  audience            = ["api://AzureADTokenExchange"]
  issuer              = "https://token.actions.githubusercontent.com"
  subject             = each.value
}

resource "azurerm_role_assignment" "sccache_uami_blob_contributor" {
  scope                            = azurerm_storage_container.sccache.id
  role_definition_name             = "Storage Blob Data Contributor"
  principal_id                     = azurerm_user_assigned_identity.sccache.principal_id
  skip_service_principal_aad_check = true
}

resource "azurerm_role_assignment" "sccache_blob_contributor" {
  for_each                         = toset(var.contributor_principal_ids)
  scope                            = azurerm_storage_container.sccache.id
  role_definition_name             = "Storage Blob Data Contributor"
  principal_id                     = each.value
  skip_service_principal_aad_check = true
}

data "azurerm_virtual_network" "ci" {
  count               = var.enable_private_endpoint ? 1 : 0
  name                = var.vnet_name
  resource_group_name = local.resource_group_name
}

data "azurerm_subnet" "ci" {
  count                = var.enable_private_endpoint ? 1 : 0
  name                 = var.subnet_name
  virtual_network_name = var.vnet_name
  resource_group_name  = local.resource_group_name
}

resource "azurerm_private_dns_zone" "blob" {
  count               = var.enable_private_endpoint ? 1 : 0
  name                = "privatelink.blob.core.windows.net"
  resource_group_name = local.resource_group_name
  tags                = local.tags
}

resource "azurerm_private_dns_zone_virtual_network_link" "blob" {
  count                 = var.enable_private_endpoint ? 1 : 0
  name                  = "pdnslink-${var.vnet_name}-blob"
  resource_group_name   = local.resource_group_name
  private_dns_zone_name = azurerm_private_dns_zone.blob[0].name
  virtual_network_id    = data.azurerm_virtual_network.ci[0].id
  registration_enabled  = false
  tags                  = local.tags
}

resource "azurerm_private_endpoint" "sccache_blob" {
  count               = var.enable_private_endpoint ? 1 : 0
  name                = "pep-${var.storage_account_name}-blob"
  location            = var.location
  resource_group_name = local.resource_group_name
  subnet_id           = data.azurerm_subnet.ci[0].id
  tags                = local.tags

  private_service_connection {
    name                           = "psc-${var.storage_account_name}-blob"
    private_connection_resource_id = azurerm_storage_account.sccache.id
    subresource_names              = ["blob"]
    is_manual_connection           = false
  }

  private_dns_zone_group {
    name                 = "default"
    private_dns_zone_ids = [azurerm_private_dns_zone.blob[0].id]
  }
}

# Preserve DenyVirtualNetworkOutbound (priority 200) while allowing TCP/443 strictly to
# this single Private Endpoint IP so CI VMs can reach sccache with zero lateral VNet access.
resource "azurerm_network_security_rule" "allow_sccache_private_endpoint" {
  count                       = var.enable_private_endpoint ? 1 : 0
  name                        = "AllowSccachePrivateEndpointHttps"
  priority                    = 110
  direction                   = "Outbound"
  access                      = "Allow"
  protocol                    = "Tcp"
  source_port_range           = "*"
  destination_port_range      = "443"
  source_address_prefix       = "*"
  destination_address_prefix  = "${azurerm_private_endpoint.sccache_blob[0].private_service_connection[0].private_ip_address}/32"
  resource_group_name         = local.resource_group_name
  network_security_group_name = var.nsg_name
}
