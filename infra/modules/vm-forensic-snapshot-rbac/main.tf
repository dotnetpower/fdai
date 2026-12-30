# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

locals {
  role_name = "FDAI VM Forensic Snapshot Reader ${substr(sha256(lower(var.target_scope_id)), 0, 8)}"
}

resource "azurerm_role_definition" "vm_forensic_snapshot_reader" {
  name        = local.role_name
  scope       = var.target_scope_id
  description = "Opt-in Dual-Lock role for FDAI Agentless OS Disk Snapshot forensic inspection on out-of-band VM deployments (AllowPrivate DiskAccess only; zero VM write, SSH, or secret export)."

  permissions {
    actions = [
      "Microsoft.Compute/virtualMachines/read",
      "Microsoft.Compute/disks/read",
      "Microsoft.Compute/snapshots/read",
      "Microsoft.Compute/snapshots/write",
      "Microsoft.Compute/snapshots/delete",
      "Microsoft.Compute/snapshots/beginGetAccess/action",
      "Microsoft.Compute/snapshots/endGetAccess/action",
      "Microsoft.Compute/diskAccesses/read",
    ]
    not_actions = [
      "Microsoft.Authorization/*/Write",
      "Microsoft.Authorization/*/Delete",
      "Microsoft.Authorization/elevateAccess/Action",
      "Microsoft.Resources/subscriptions/resourceGroups/delete",
      "Microsoft.Authorization/locks/delete",
      "Microsoft.Subscription/*",
      "*/listKeys/action",
      "*/listSecrets/action",
      "Microsoft.KeyVault/vaults/purge/action",
      "Microsoft.Compute/virtualMachines/write",
      "Microsoft.Compute/virtualMachines/delete",
      "Microsoft.Compute/virtualMachines/capture/action",
      "Microsoft.Compute/virtualMachines/runCommand/action",
      "Microsoft.Compute/virtualMachines/runCommands/*",
      "Microsoft.Compute/disks/beginGetAccess/action",
      "Microsoft.Compute/images/write",
      "Microsoft.Compute/galleries/*/write",
      "Microsoft.Compute/snapshots/export/action",
    ]
    data_actions = []
    not_data_actions = [
      "Microsoft.KeyVault/vaults/secrets/getSecret/action",
      "Microsoft.KeyVault/vaults/secrets/setSecret/action",
      "Microsoft.KeyVault/vaults/secrets/delete/action",
    ]
  }

  assignable_scopes = [var.target_scope_id]

  lifecycle {
    precondition {
      condition     = !var.allow_private_only || var.disk_access_resource_id != ""
      error_message = "When allow_private_only is true, disk_access_resource_id must reference a Microsoft.Compute/diskAccesses Private Link resource."
    }
  }
}

resource "azurerm_role_assignment" "vm_forensic_snapshot_reader" {
  scope              = var.target_scope_id
  role_definition_id = azurerm_role_definition.vm_forensic_snapshot_reader.role_definition_resource_id
  principal_id       = var.scanner_principal_id
  principal_type     = "ServicePrincipal"
}
