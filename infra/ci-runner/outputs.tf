# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "resource_group_name" {
  value = azurerm_resource_group.ci.name
}

output "vm_names" {
  value = { for slot, vm in azurerm_linux_virtual_machine.ci : slot => vm.name }
}

output "runner_labels" {
  value = ["self-hosted", "Linux", "X64", "fdai-ci", "fdai-ci-ssd"]
}
