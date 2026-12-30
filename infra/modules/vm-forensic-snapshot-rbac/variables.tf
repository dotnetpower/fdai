# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "target_scope_id" {
  description = "Exact Azure Resource Group or Virtual Machine ARM resource id opted into Danger Zone forensic snapshot inspection. Subscription-wide scopes are rejected."
  type        = string

  validation {
    condition = (
      can(regex("(?i)^/subscriptions/[^/]+/resourceGroups/[^/]+$", var.target_scope_id)) ||
      can(regex("(?i)^/subscriptions/[^/]+/resourceGroups/[^/]+/providers/Microsoft\\.Compute/virtualMachines/[^/]+$", var.target_scope_id))
    )
    error_message = "target_scope_id must be a specific Azure Resource Group or Virtual Machine ARM resource id (subscription-wide scope is forbidden)."
  }
}

variable "scanner_principal_id" {
  description = "Object id of the isolated FDAI code-security scanner Managed Identity."
  type        = string

  validation {
    condition     = can(regex("^[0-9a-fA-F-]{36}$", var.scanner_principal_id))
    error_message = "scanner_principal_id must be a valid Entra object UUID."
  }
}

variable "allow_private_only" {
  description = "Enforce networkAccessPolicy=AllowPrivate by requiring a Microsoft.Compute/diskAccesses resource id."
  type        = bool
  default     = true
}

variable "disk_access_resource_id" {
  description = "Optional Microsoft.Compute/diskAccesses ARM resource id used to enforce networkAccessPolicy=AllowPrivate for Private Network VMs."
  type        = string
  default     = ""

  validation {
    condition = (
      var.disk_access_resource_id == "" ||
      can(regex("(?i)^/subscriptions/[^/]+/resourceGroups/[^/]+/providers/Microsoft\\.Compute/diskAccesses/[^/]+$", var.disk_access_resource_id))
    )
    error_message = "disk_access_resource_id must be empty or a Microsoft.Compute/diskAccesses ARM resource id."
  }
}
