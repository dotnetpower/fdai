# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "role_definition_id" {
  description = "Scope-bounded opt-in custom role granted to the isolated forensic scanner identity."
  value       = azurerm_role_definition.vm_forensic_snapshot_reader.role_definition_resource_id
}

output "role_name" {
  description = "Deterministic custom role name bound to the opted-in target scope."
  value       = local.role_name
}

output "disk_access_resource_id" {
  description = "Private DiskAccess ARM resource id for AllowPrivate snapshot transport."
  value       = var.disk_access_resource_id
}
