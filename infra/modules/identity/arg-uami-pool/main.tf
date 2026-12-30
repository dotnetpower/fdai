# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Customer-agnostic Hub-subscription UAMI Pool (1..=20 read-only Reader identities)
# for sharded multi-subscription Azure Resource Graph (ARG) 5-second change detection.

locals {
  uami_indices = [for i in range(var.uami_count) : format("%02d", i)]
  scope_bindings = flatten([
    for s_idx, scope in var.target_subscription_scopes : {
      key        = "${format("%02d", s_idx % var.uami_count)}::${s_idx}"
      uami_index = format("%02d", s_idx % var.uami_count)
      scope      = scope
    }
  ])
}

resource "azurerm_user_assigned_identity" "arg_pool" {
  for_each            = toset(local.uami_indices)
  name                = "${var.name_prefix}-${each.value}"
  location            = var.location
  resource_group_name = var.hub_resource_group_name
  tags = merge(var.tags, {
    fdai_component = "arg-uami-pool"
    fdai_pool_slot = each.value
  })
}

resource "azurerm_role_assignment" "arg_reader" {
  for_each             = { for b in local.scope_bindings : b.key => b }
  scope                = each.value.scope
  role_definition_name = "Reader"
  principal_id         = azurerm_user_assigned_identity.arg_pool[each.value.uami_index].principal_id
}
