# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "id" {
  value = azurerm_storage_account.case_history.id
}

output "name" {
  value = azurerm_storage_account.case_history.name
}

output "container_url" {
  value = "${azurerm_storage_account.case_history.primary_blob_endpoint}${azurerm_storage_container.case_history.name}"
}

output "installation_role_proofs" {
  description = "Digests of the strong roles that this configuration gave (assignment, account and role). Core accepts a role as a part of the installation only when the Activity Log shows exactly this assignment. The input installation_role_proofs of infra/services/core-control-plane takes them."
  value = [for role in concat([azurerm_role_assignment.deployer_data_owner], azurerm_role_assignment.terraform_runner_data_owner) :
    substr(sha256(lower("${role.id}|${role.principal_id}|${basename(role.role_definition_id)}")), 0, 32)
  ]
}
