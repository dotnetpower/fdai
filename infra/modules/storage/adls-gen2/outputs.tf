# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "id" {
  value = azurerm_storage_account.documents.id
}

output "name" {
  value = azurerm_storage_account.documents.name
}

output "primary_dfs_endpoint" {
  value = azurerm_storage_account.documents.primary_dfs_endpoint
}

output "primary_blob_endpoint" {
  value = azurerm_storage_account.documents.primary_blob_endpoint
}

output "source_file_system" {
  value = azurerm_storage_data_lake_gen2_filesystem.documents.name
}

output "derived_file_system" {
  value = azurerm_storage_data_lake_gen2_filesystem.derived.name
}

output "installation_role_proofs" {
  description = "Digests of the strong roles that this configuration gave (assignment, account and role). Core accepts a role as a part of the installation only when the Activity Log shows exactly this assignment. The input installation_role_proofs of infra/services/core-control-plane takes them."
  value = [for role in [azurerm_role_assignment.deployer_data_owner] :
    substr(sha256(lower("${role.id}|${role.principal_id}|${basename(role.role_definition_id)}")), 0, 32)
  ]
}
