# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "subscription_id" {
  type        = string
  description = "Explicitly approved Azure subscription. Supply outside source control."
}

variable "resource_group_name" {
  type = string
}

variable "location" {
  type = string
}

variable "name" {
  type        = string
  description = "Resource name stem for the isolated CI host."
}

variable "ssh_public_key" {
  type = string
}

variable "vm_size" {
  type        = string
  default     = "Standard_D16ads_v5"
  description = "NVMe-backed VM SKU with local temporary SSD (/mnt). Use Standard_D8ads_v5 for 1-2 listeners or Standard_D16ads_v5 for up to 5 listeners."
  validation {
    condition     = can(regex("^Standard_D(8|16|32)a?ds_v[456]$", var.vm_size))
    error_message = "vm_size must be an NVMe-backed D-series SKU (8, 16, or 32 vCPU, v4-v6) so /mnt local temporary SSD is present."
  }
}

variable "use_spot" {
  type        = bool
  default     = false
  description = "Opt-in Azure Spot VM priority with Deallocate eviction policy for lower-cost ephemeral/retryable CI workloads."
}

variable "address_space" {
  type    = string
  default = "10.240.0.0/24"
}

variable "runner_version" {
  type    = string
  default = "2.338.2"
}

variable "runner_sha256" {
  type    = string
  default = "baebf204307bac6193480852732f0aba2ae97b6c5597c244f4d5558390147c40"

  validation {
    condition     = can(regex("^[a-f0-9]{64}$", var.runner_sha256))
    error_message = "Supply the official runner archive SHA-256."
  }
}

variable "additional_tags" {
  type    = map(string)
  default = {}
}

variable "egress_ip_tags" {
  type        = map(string)
  default     = {}
  description = "Exact policy-owned IP tags observed on the approved outbound address."
}

variable "runners" {
  type = map(object({
    tier    = string
    vm_size = optional(string)
  }))
  default     = { "1" = { tier = "baseline" } }
  description = "Runner VMs by slot number. Baseline runners stay on; demand runners start only for waiting jobs."

  validation {
    condition     = alltrue([for r in values(var.runners) : contains(["baseline", "demand"], r.tier)])
    error_message = "Each runner tier must be baseline or demand."
  }

  validation {
    condition     = alltrue([for slot in keys(var.runners) : can(regex("^[1-9][0-9]?$", slot))])
    error_message = "Runner slots must be numbers from 1 to 99."
  }
}

variable "demand_idle_stop_minutes" {
  type        = number
  default     = 15
  description = "Minutes without a job before a demand runner powers itself off."

  validation {
    condition     = var.demand_idle_stop_minutes >= 5
    error_message = "Keep demand runners for at least 5 idle minutes."
  }
}

variable "os_disk_storage_account_type" {
  type    = string
  default = "Premium_LRS"
}

variable "extra_address_spaces" {
  type        = list(string)
  default     = []
  description = "Additional VNet ranges for sibling CI roots such as infra/ci-runner-scaler."
}
