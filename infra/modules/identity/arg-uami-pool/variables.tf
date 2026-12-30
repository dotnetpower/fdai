# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "hub_resource_group_name" {
  description = "Resource group in the central Hub subscription where the ARG reader UAMI pool is provisioned."
  type        = string
}

variable "location" {
  description = "Azure region for the Hub ARG reader UAMI pool."
  type        = string
}

variable "name_prefix" {
  description = "Customer-agnostic naming prefix for the ARG UAMI pool identities."
  type        = string
  default     = "fdai-arg-reader"
}

variable "uami_count" {
  description = "Number of read-only UAMIs to create in the Hub subscription (1..=20 to stay within tenant ARG throughput limits)."
  type        = number
  default     = 4

  validation {
    condition     = var.uami_count >= 1 && var.uami_count <= 20
    error_message = "uami_count must be between 1 and 20 (MAX_ARG_UAMI_POOL_SIZE = 20)."
  }
}

variable "target_subscription_scopes" {
  description = "List of target Azure subscription resource scopes (/subscriptions/<id>) assigned read-only Reader RBAC."
  type        = list(string)
  default     = []
}

variable "tags" {
  description = "Resource tags applied to all UAMIs in the pool."
  type        = map(string)
  default     = {}
}
