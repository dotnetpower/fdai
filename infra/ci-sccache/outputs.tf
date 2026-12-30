# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "storage_account_name" {
  value = azurerm_storage_account.sccache.name
}

output "storage_account_id" {
  value = azurerm_storage_account.sccache.id
}

output "blob_container_name" {
  value = azurerm_storage_container.sccache.name
}

output "blob_container_id" {
  value = azurerm_storage_container.sccache.id
}

output "oidc_client_id" {
  value = azurerm_user_assigned_identity.sccache.client_id
}

output "oidc_principal_id" {
  value = azurerm_user_assigned_identity.sccache.principal_id
}

output "oidc_tenant_id" {
  value = azurerm_user_assigned_identity.sccache.tenant_id
}

output "private_endpoint_ip" {
  value = var.enable_private_endpoint ? azurerm_private_endpoint.sccache_blob[0].private_service_connection[0].private_ip_address : null
}
