# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "region" {
  description = "Azure region for the hub. Use the region of the spokes and confirm that the subscription can create VMs there."
  type        = string
}

variable "region_short" {
  description = "Short region token used in resource names."
  type        = string

  validation {
    condition     = can(regex("^[a-z0-9]{2,8}$", var.region_short))
    error_message = "region_short must contain 2-8 lowercase ASCII letters or digits."
  }
}

variable "hub_address_space" {
  description = "Hub VNet CIDR. It must not overlap any spoke, the VPN client pool, or the workstation LAN."
  type        = string
  default     = "10.72.0.0/24"

  validation {
    condition     = can(cidrhost(var.hub_address_space, 0)) && tonumber(split("/", var.hub_address_space)[1]) <= 25
    error_message = "hub_address_space must be a valid CIDR of /25 or larger."
  }
}

variable "vpn_client_address_pool" {
  description = "Address pool assigned to connected P2S clients. It must not overlap any connected network."
  type        = string
  default     = "172.29.250.0/24"

  validation {
    condition     = can(cidrhost(var.vpn_client_address_pool, 0))
    error_message = "vpn_client_address_pool must be a valid CIDR."
  }
}

variable "spoke_address_prefixes" {
  description = "Spoke source prefixes that the hub appliance accepts and translates for outbound traffic."
  type        = list(string)
  default     = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"]

  validation {
    condition     = length(var.spoke_address_prefixes) > 0 && alltrue([for p in var.spoke_address_prefixes : can(cidrhost(p, 0))])
    error_message = "spoke_address_prefixes must contain at least one valid CIDR."
  }
}

variable "entra_audience" {
  description = "Microsoft-registered Azure VPN Client audience for the active Azure cloud."
  type        = string

  validation {
    condition = (
      can(regex("^[0-9a-fA-F-]{36}$", var.entra_audience)) &&
      var.entra_audience != "00000000-0000-0000-0000-000000000000"
    )
    error_message = "entra_audience must be the non-placeholder GUID supplied by the Microsoft P2S documentation."
  }
}

variable "gateway_sku" {
  description = "Availability-zone-capable VPN Gateway SKU."
  type        = string
  default     = "VpnGw1AZ"

  validation {
    condition     = contains(["VpnGw1AZ", "VpnGw2AZ", "VpnGw3AZ", "VpnGw4AZ", "VpnGw5AZ"], var.gateway_sku)
    error_message = "gateway_sku must be an availability-zone-capable SKU that supports OpenVPN P2S connections."
  }
}

variable "appliance_vm_size" {
  description = "VM size of the Linux forwarding appliance."
  type        = string
  default     = "Standard_B2als_v2"
}

variable "appliance_admin_ssh_public_key" {
  description = "SSH public key required by Azure at VM creation. The appliance has no public IP."
  type        = string
}

variable "additional_tags" {
  description = "Additional generic tags for the hub resources."
  type        = map(string)
  default     = {}
}
