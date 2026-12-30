# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

data "azurerm_client_config" "current" {}

locals {
  suffix = "fdai-dev-hub-${var.region_short}"
  tags = merge({
    "fdai:managed"    = "true"
    "fdai:workload"   = "fdai"
    "fdai:env"        = "dev"
    "fdai:layer"      = "developer-hub-network"
    "fdai:managed-by" = "terraform"
  }, var.additional_tags)

  newbits          = 27 - tonumber(split("/", var.hub_address_space)[1])
  gateway_prefix   = cidrsubnet(var.hub_address_space, local.newbits, 0)
  appliance_prefix = cidrsubnet(var.hub_address_space, local.newbits, 1)
  ilb_ip           = cidrhost(local.appliance_prefix, 4)
  appliance_ip     = cidrhost(local.appliance_prefix, 8)
}

resource "azurerm_resource_group" "hub" {
  name     = "rg-${local.suffix}"
  location = var.region
  tags     = local.tags
}

resource "azurerm_virtual_network" "hub" {
  name                = "vnet-${local.suffix}"
  location            = azurerm_resource_group.hub.location
  resource_group_name = azurerm_resource_group.hub.name
  address_space       = [var.hub_address_space]
  tags                = local.tags
}

resource "azurerm_subnet" "gateway" {
  # checkov:skip=CKV2_AZURE_31:Azure VPN Gateway exclusively owns GatewaySubnet; associating an NSG is not a supported gateway design.
  name                            = "GatewaySubnet"
  resource_group_name             = azurerm_resource_group.hub.name
  virtual_network_name            = azurerm_virtual_network.hub.name
  address_prefixes                = [local.gateway_prefix]
  default_outbound_access_enabled = false
}

resource "azurerm_subnet" "appliance" {
  name                            = "snet-appliance"
  resource_group_name             = azurerm_resource_group.hub.name
  virtual_network_name            = azurerm_virtual_network.hub.name
  address_prefixes                = [local.appliance_prefix]
  default_outbound_access_enabled = false
}

resource "azurerm_network_security_group" "appliance" {
  name                = "nsg-${local.suffix}-appliance"
  location            = azurerm_resource_group.hub.location
  resource_group_name = azurerm_resource_group.hub.name
  tags                = local.tags

  # The default VNet rule covers only private destinations. Forwarded packets keep their
  # Internet destination, so they need this rule.
  security_rule {
    name                       = "allow-spoke-forwarding"
    priority                   = 100
    direction                  = "Inbound"
    access                     = "Allow"
    protocol                   = "*"
    source_port_range          = "*"
    destination_port_range     = "*"
    source_address_prefixes    = var.spoke_address_prefixes
    destination_address_prefix = "*"
  }
}

resource "azurerm_subnet_network_security_group_association" "appliance" {
  subnet_id                 = azurerm_subnet.appliance.id
  network_security_group_id = azurerm_network_security_group.appliance.id
}

# Hub egress. These hub addresses are the only public IPs in the topology; spokes have none.
resource "azurerm_public_ip" "egress" {
  name                = "pip-ng-${local.suffix}"
  location            = azurerm_resource_group.hub.location
  resource_group_name = azurerm_resource_group.hub.name
  allocation_method   = "Static"
  sku                 = "Standard"
  tags                = local.tags

  lifecycle {
    ignore_changes = [ip_tags]
  }
}

resource "azurerm_nat_gateway" "egress" {
  name                = "ng-${local.suffix}"
  location            = azurerm_resource_group.hub.location
  resource_group_name = azurerm_resource_group.hub.name
  sku_name            = "Standard"
  tags                = local.tags
}

resource "azurerm_nat_gateway_public_ip_association" "egress" {
  nat_gateway_id       = azurerm_nat_gateway.egress.id
  public_ip_address_id = azurerm_public_ip.egress.id
}

resource "azurerm_subnet_nat_gateway_association" "appliance" {
  subnet_id      = azurerm_subnet.appliance.id
  nat_gateway_id = azurerm_nat_gateway.egress.id
}

resource "azurerm_lb" "appliance" {
  name                = "lbi-${local.suffix}"
  location            = azurerm_resource_group.hub.location
  resource_group_name = azurerm_resource_group.hub.name
  sku                 = "Standard"
  tags                = local.tags

  frontend_ip_configuration {
    name                          = "appliance"
    subnet_id                     = azurerm_subnet.appliance.id
    private_ip_address_allocation = "Static"
    private_ip_address            = local.ilb_ip
  }
}

resource "azurerm_lb_backend_address_pool" "appliance" {
  name            = "appliance"
  loadbalancer_id = azurerm_lb.appliance.id
}

resource "azurerm_lb_probe" "appliance" {
  name                = "dns-tcp"
  loadbalancer_id     = azurerm_lb.appliance.id
  protocol            = "Tcp"
  port                = 53
  interval_in_seconds = 5
}

resource "azurerm_lb_rule" "ha_ports" {
  name                           = "ha-ports"
  loadbalancer_id                = azurerm_lb.appliance.id
  protocol                       = "All"
  frontend_port                  = 0
  backend_port                   = 0
  frontend_ip_configuration_name = "appliance"
  backend_address_pool_ids       = [azurerm_lb_backend_address_pool.appliance.id]
  probe_id                       = azurerm_lb_probe.appliance.id
}

resource "azurerm_network_interface" "appliance" {
  # checkov:skip=CKV_AZURE_118:IP forwarding is the purpose of this appliance.
  name                  = "nic-${local.suffix}-appliance"
  location              = azurerm_resource_group.hub.location
  resource_group_name   = azurerm_resource_group.hub.name
  ip_forwarding_enabled = true
  # The hub VNet points its clients at this appliance. The appliance itself asks Azure DNS,
  # otherwise its queries would loop back to itself.
  dns_servers = ["168.63.129.16"]
  tags        = local.tags

  ip_configuration {
    name                          = "primary"
    subnet_id                     = azurerm_subnet.appliance.id
    private_ip_address_allocation = "Static"
    private_ip_address            = local.appliance_ip
  }
}

resource "azurerm_network_interface_backend_address_pool_association" "appliance" {
  network_interface_id    = azurerm_network_interface.appliance.id
  ip_configuration_name   = "primary"
  backend_address_pool_id = azurerm_lb_backend_address_pool.appliance.id
}

resource "azurerm_linux_virtual_machine" "appliance" {
  # checkov:skip=CKV_AZURE_50:Run Command through the Azure agent is the only management path because the appliance has no public IP.
  name                            = "vm-${local.suffix}-appliance"
  location                        = azurerm_resource_group.hub.location
  resource_group_name             = azurerm_resource_group.hub.name
  size                            = var.appliance_vm_size
  admin_username                  = "fdaiadmin"
  disable_password_authentication = true
  network_interface_ids           = [azurerm_network_interface.appliance.id]
  secure_boot_enabled             = true
  vtpm_enabled                    = true
  encryption_at_host_enabled      = true
  custom_data = base64encode(templatefile("${path.module}/appliance.cloud-init.yaml.tftpl", {
    appliance_ip = local.appliance_ip
  }))
  tags = local.tags

  admin_ssh_key {
    username   = "fdaiadmin"
    public_key = var.appliance_admin_ssh_public_key
  }

  os_disk {
    caching              = "ReadWrite"
    storage_account_type = "StandardSSD_LRS"
  }

  source_image_reference {
    publisher = "Canonical"
    offer     = "ubuntu-24_04-lts"
    sku       = "server"
    version   = "latest"
  }

  boot_diagnostics {}

  lifecycle {
    # Cost automation in some tenants moves the disk to a cheaper type while the VM is stopped.
    # Terraform would answer by replacing the VM.
    ignore_changes = [os_disk[0].storage_account_type]
  }

  depends_on = [
    azurerm_subnet_nat_gateway_association.appliance,
    azurerm_subnet_network_security_group_association.appliance,
  ]
}

# P2S clients receive the VNet DNS servers in their generated profile.
resource "azurerm_virtual_network_dns_servers" "hub" {
  # checkov:skip=CKV_AZURE_182:The address is a load-balancer frontend, not a single resolver host.
  virtual_network_id = azurerm_virtual_network.hub.id
  dns_servers        = [local.ilb_ip]
}

resource "azurerm_public_ip" "vpn_gateway" {
  name                = "pip-vpng-${local.suffix}"
  location            = azurerm_resource_group.hub.location
  resource_group_name = azurerm_resource_group.hub.name
  allocation_method   = "Static"
  sku                 = "Standard"
  zones               = ["1", "2", "3"]
  tags                = local.tags

  lifecycle {
    ignore_changes = [ip_tags]
  }
}

resource "azurerm_virtual_network_gateway" "hub" {
  name                = "vpng-${local.suffix}"
  location            = azurerm_resource_group.hub.location
  resource_group_name = azurerm_resource_group.hub.name
  type                = "Vpn"
  vpn_type            = "RouteBased"
  active_active       = false
  bgp_enabled         = false
  sku                 = var.gateway_sku
  tags                = local.tags

  ip_configuration {
    name                          = "gateway"
    public_ip_address_id          = azurerm_public_ip.vpn_gateway.id
    private_ip_address_allocation = "Dynamic"
    subnet_id                     = azurerm_subnet.gateway.id
  }

  vpn_client_configuration {
    address_space        = [var.vpn_client_address_pool]
    vpn_client_protocols = ["OpenVPN"]
    vpn_auth_types       = ["AAD"]
    aad_tenant           = "https://login.microsoftonline.com/${data.azurerm_client_config.current.tenant_id}/"
    aad_audience         = var.entra_audience
    aad_issuer           = "https://sts.windows.net/${data.azurerm_client_config.current.tenant_id}/"
  }
}
