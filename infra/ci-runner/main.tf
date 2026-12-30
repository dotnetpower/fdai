# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

locals {
  tags = merge({
    "fdai:managed"    = "true"
    "fdai:workload"   = "ci"
    "fdai:env"        = "dev"
    "fdai:layer"      = "ci-runner"
    "fdai:managed-by" = "terraform"
    "fdai:vertical"   = "shared"
  }, var.additional_tags)

  # The first runner keeps the bare name stem so an existing single-VM host stays in place.
  runner_names = { for slot, _ in var.runners : slot => slot == "1" ? var.name : "${var.name}-${slot}" }
}

resource "azurerm_resource_group" "ci" {
  name     = var.resource_group_name
  location = var.location
  tags     = local.tags
}

resource "azurerm_virtual_network" "ci" {
  name                = "vnet-${var.name}"
  resource_group_name = azurerm_resource_group.ci.name
  location            = var.location
  address_space       = concat([var.address_space], var.extra_address_spaces)
  tags                = local.tags
}

resource "azurerm_subnet" "ci" {
  name                            = "snet-ci"
  resource_group_name             = azurerm_resource_group.ci.name
  virtual_network_name            = azurerm_virtual_network.ci.name
  address_prefixes                = [var.address_space]
  default_outbound_access_enabled = false
}

resource "azurerm_network_security_group" "ci" {
  name                = "nsg-${var.name}"
  resource_group_name = azurerm_resource_group.ci.name
  location            = var.location
  tags                = local.tags
}

# Separate rule resources, because infra/ci-sccache adds its own rule to this group and
# inline rules would delete it on the next apply.
resource "azurerm_network_security_rule" "deny_inbound" {
  name                        = "DenyAllInbound"
  priority                    = 100
  direction                   = "Inbound"
  access                      = "Deny"
  protocol                    = "*"
  source_port_range           = "*"
  destination_port_range      = "*"
  source_address_prefix       = "*"
  destination_address_prefix  = "*"
  resource_group_name         = azurerm_resource_group.ci.name
  network_security_group_name = azurerm_network_security_group.ci.name
}

resource "azurerm_network_security_rule" "deny_vnet_outbound" {
  name                        = "DenyVirtualNetworkOutbound"
  priority                    = 200
  direction                   = "Outbound"
  access                      = "Deny"
  protocol                    = "*"
  source_port_range           = "*"
  destination_port_range      = "*"
  source_address_prefix       = "*"
  destination_address_prefix  = "VirtualNetwork"
  resource_group_name         = azurerm_resource_group.ci.name
  network_security_group_name = azurerm_network_security_group.ci.name
}

resource "azurerm_subnet_network_security_group_association" "ci" {
  subnet_id                 = azurerm_subnet.ci.id
  network_security_group_id = azurerm_network_security_group.ci.id
}

# This address belongs only to outbound NAT, never to the VM's NIC.
resource "azurerm_public_ip" "egress" {
  name                = "pip-${var.name}-egress"
  resource_group_name = azurerm_resource_group.ci.name
  location            = var.location
  allocation_method   = "Static"
  sku                 = "Standard"
  ip_tags             = var.egress_ip_tags
  tags                = local.tags
}

resource "azurerm_nat_gateway" "ci" {
  name                = "ng-${var.name}"
  resource_group_name = azurerm_resource_group.ci.name
  location            = var.location
  sku_name            = "Standard"
  tags                = local.tags
}

resource "azurerm_nat_gateway_public_ip_association" "ci" {
  nat_gateway_id       = azurerm_nat_gateway.ci.id
  public_ip_address_id = azurerm_public_ip.egress.id
}

resource "azurerm_subnet_nat_gateway_association" "ci" {
  subnet_id      = azurerm_subnet.ci.id
  nat_gateway_id = azurerm_nat_gateway.ci.id
}

# The subnet NSG association above protects this NIC, and VM creation depends on it.
# Trivy AZU-0068 only recognizes a direct NIC association for this standalone root.
#trivy:ignore:AZU-0068
resource "azurerm_network_interface" "ci" {
  for_each            = var.runners
  name                = "nic-${local.runner_names[each.key]}"
  resource_group_name = azurerm_resource_group.ci.name
  location            = var.location
  tags                = local.tags

  ip_configuration {
    name                          = "internal"
    subnet_id                     = azurerm_subnet.ci.id
    private_ip_address_allocation = "Dynamic"
  }

  lifecycle {
    # Adopted NICs may carry another label for the same configuration.
    ignore_changes = [ip_configuration[0].name]
  }
}

resource "azurerm_linux_virtual_machine" "ci" {
  # checkov:skip=CKV_AZURE_50:Protected Azure Run Command enrollment/readback requires the VM agent on this inbound-denied host; no deployment extension is provisioned.
  for_each                        = var.runners
  name                            = "vm-${local.runner_names[each.key]}"
  resource_group_name             = azurerm_resource_group.ci.name
  location                        = var.location
  size                            = coalesce(each.value.vm_size, var.vm_size)
  priority                        = var.use_spot ? "Spot" : "Regular"
  eviction_policy                 = var.use_spot ? "Deallocate" : null
  max_bid_price                   = var.use_spot ? -1 : null
  admin_username                  = "ciadmin"
  disable_password_authentication = true
  network_interface_ids           = [azurerm_network_interface.ci[each.key].id]
  encryption_at_host_enabled      = true
  secure_boot_enabled             = true
  vtpm_enabled                    = true
  patch_mode                      = "AutomaticByPlatform"
  patch_assessment_mode           = "AutomaticByPlatform"
  tags = merge(local.tags, {
    "fdai:ci-pool" = "docker"
    "fdai:ci-tier" = each.value.tier
  })

  admin_ssh_key {
    username   = "ciadmin"
    public_key = var.ssh_public_key
  }

  os_disk {
    name                 = "osdisk-${local.runner_names[each.key]}"
    caching              = "ReadWrite"
    storage_account_type = var.os_disk_storage_account_type
    disk_size_gb         = 256
  }

  source_image_reference {
    publisher = "Canonical"
    offer     = "ubuntu-24_04-lts"
    sku       = "server"
    version   = "latest"
  }

  custom_data = base64encode(templatefile("${path.module}/cloud-init.yaml.tftpl", {
    runner_version = var.runner_version
    runner_sha256  = var.runner_sha256

    idle_stop_minutes = each.value.tier == "demand" ? var.demand_idle_stop_minutes : 0
    idle_stop_script  = file("${path.module}/idle-stop.sh")

    toolchain_manifest    = file("${path.module}/toolchain.json")
    toolchain_provisioner = file("${path.module}/provision-toolchain.sh")
  }))

  depends_on = [
    azurerm_network_security_rule.deny_inbound,
    azurerm_network_security_rule.deny_vnet_outbound,
    azurerm_subnet_network_security_group_association.ci,
    azurerm_nat_gateway_public_ip_association.ci,
    azurerm_subnet_nat_gateway_association.ci,
  ]

  lifecycle {
    # These inputs only take effect at first boot, and each one would replace a registered
    # runner. Converge live hosts through Run Command instead. "fdai:ci-hold" is an operator
    # switch that tells the scaler to leave one VM alone.
    ignore_changes = [admin_ssh_key, custom_data, tags["fdai:ci-hold"]]
  }
}

moved {
  from = azurerm_network_interface.ci
  to   = azurerm_network_interface.ci["1"]
}

moved {
  from = azurerm_linux_virtual_machine.ci
  to   = azurerm_linux_virtual_machine.ci["1"]
}
