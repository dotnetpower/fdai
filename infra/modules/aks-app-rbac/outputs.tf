# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "role_definition_id" {
  description = "Cluster-scoped custom role granted to the executor identity."
  value       = azurerm_role_definition.aks_app_operator.role_definition_resource_id
}
