# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

resource "azurerm_user_assigned_identity" "primary" {
  name                = var.name
  resource_group_name = var.resource_group_name
  location            = var.location
  tags                = var.tags
}

