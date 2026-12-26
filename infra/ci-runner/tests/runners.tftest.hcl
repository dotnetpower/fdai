mock_provider "azurerm" {}

variables {
  subscription_id     = "00000000-0000-0000-0000-000000000000"
  resource_group_name = "rg-example"
  location            = "westus3"
  name                = "example"
  vm_size             = "Standard_D8ds_v4"
  use_spot            = true
  ssh_public_key      = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIINQ5s39jzg5iUHYFghMBsej3gR0nsWGwRW+zlU4q4aC example"
}

override_resource {
  target = azurerm_network_interface.ci
  values = { id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.Network/networkInterfaces/nic-example" }
}

run "single_runner_keeps_its_name" {
  command = plan
  assert {
    condition     = keys(azurerm_linux_virtual_machine.ci) == ["1"] && azurerm_linux_virtual_machine.ci["1"].name == "vm-example"
    error_message = "The default must stay one baseline VM with the bare name stem."
  }
}

run "tiers" {
  command = plan
  variables {
    runners = { "1" = { tier = "baseline" }, "5" = { tier = "demand" } }
  }
  assert {
    condition     = azurerm_linux_virtual_machine.ci["5"].name == "vm-example-5" && azurerm_linux_virtual_machine.ci["5"].tags["fdai:ci-tier"] == "demand"
    error_message = "Demand runners need a slot name and the demand tier tag."
  }
  assert {
    condition     = alltrue([for vm in azurerm_linux_virtual_machine.ci : vm.encryption_at_host_enabled])
    error_message = "Every runner must encrypt its disks, caches, and temporary SSD at the host."
  }
  assert {
    condition     = strcontains(base64decode(azurerm_linux_virtual_machine.ci["5"].custom_data), "enable --now fdai-ci-idle-stop.timer") && !strcontains(base64decode(azurerm_linux_virtual_machine.ci["1"].custom_data), "fdai-ci-idle-stop")
    error_message = "Only demand runners may power themselves off."
  }
  assert {
    condition     = alltrue([for vm in azurerm_linux_virtual_machine.ci : can(yamldecode(base64decode(vm.custom_data)))])
    error_message = "cloud-init must render as valid YAML for both tiers."
  }
}

run "rejects_unknown_tier" {
  command = plan
  variables { runners = { "1" = { tier = "burst" } } }
  expect_failures = [var.runners]
}
