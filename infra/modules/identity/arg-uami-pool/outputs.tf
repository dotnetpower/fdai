# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "uami_pool" {
  description = "Provisioned Hub ARG UAMI pool metadata (name, client_id, principal_id, resource_id)."
  value = {
    for idx, u in azurerm_user_assigned_identity.arg_pool : idx => {
      name         = u.name
      client_id    = u.client_id
      principal_id = u.principal_id
      resource_id  = u.id
    }
  }
}

output "uami_client_ids" {
  description = "Ordered list of client IDs to pass into ArgUamiPoolConfig."
  value       = [for idx in sort(keys(azurerm_user_assigned_identity.arg_pool)) : azurerm_user_assigned_identity.arg_pool[idx].client_id]
}
