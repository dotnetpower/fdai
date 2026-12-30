# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "subscription_id" {
  description = "Subscription that owns the hub."
  value       = data.azurerm_client_config.current.subscription_id
  sensitive   = true
}

output "resource_group_name" {
  description = "Resource group that contains only the hub resources."
  value       = azurerm_resource_group.hub.name
}

output "hub_vnet_id" {
  description = "Hub VNet resource ID to enter in the FDAI deployment settings."
  value       = azurerm_virtual_network.hub.id
}

output "hub_next_hop_ip" {
  description = "Internal load balancer address used as the spoke default-route next hop and DNS server."
  value       = local.ilb_ip
}

output "vpn_gateway_name" {
  description = "VPN Gateway used to generate the Azure VPN Client profile."
  value       = azurerm_virtual_network_gateway.hub.name
}

output "vpn_client_address_pool" {
  description = "Source range of connected P2S clients."
  value       = var.vpn_client_address_pool
}
