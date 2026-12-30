# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "subscription_id" {
  type        = string
  description = "Explicitly approved Azure subscription. Supply outside source control."
}

variable "resource_group_name" {
  type        = string
  default     = "rg-fdai-ci-docker-wus3"
  description = "Resource group hosting the shared CI sccache storage account (CAF prefix rg-)."
  validation {
    condition     = can(regex("^rg-[a-z0-9-]+$", var.resource_group_name))
    error_message = "resource_group_name must follow Microsoft CAF rg-* naming."
  }
}

variable "create_resource_group" {
  type        = bool
  default     = false
  description = "Create resource_group_name instead of reusing an existing CI resource group."
}

variable "location" {
  type        = string
  default     = "westus3"
  description = "Azure region co-located with the fdai-ci-docker runners."
}

variable "storage_account_name" {
  type        = string
  default     = "stfdaicicachewus3"
  description = "Globally unique CAF storage account name (st*, 3-24 lowercase alphanumeric)."
  validation {
    condition     = can(regex("^st[a-z0-9]{1,22}$", var.storage_account_name))
    error_message = "storage_account_name must follow Microsoft CAF st* naming (3-24 lowercase alphanumeric)."
  }
}

variable "container_name" {
  type        = string
  default     = "sccache"
  description = "Private Blob container storing compiled Rust crate artifacts."
}

variable "retention_days" {
  type        = number
  default     = 30
  description = "Automatic lifecycle expiration (days after last modification) for sccache objects."
  validation {
    condition     = var.retention_days >= 7 && var.retention_days <= 90
    error_message = "retention_days must be between 7 and 90."
  }
}

variable "github_repository" {
  type        = string
  default     = "dotnetpower/fdai"
  description = "GitHub owner/repository allowed to authenticate via OIDC federated identity credentials."
}

variable "uami_name" {
  type        = string
  default     = "id-fdai-ci-sccache-wus3"
  description = "CAF user-assigned managed identity name (id-*) for passwordless GitHub Actions OIDC sccache access."
  validation {
    condition     = can(regex("^id-[a-z0-9-]+$", var.uami_name))
    error_message = "uami_name must follow Microsoft CAF id-* naming."
  }
}

variable "vnet_name" {
  type        = string
  default     = "vnet-fdai-ci-docker-wus3"
  description = "Existing CI runner VNet to attach the sccache Private Endpoint and Private DNS Zone."
}

variable "subnet_name" {
  type        = string
  default     = "snet-ci"
  description = "Existing CI runner subnet inside vnet_name hosting the sccache Private Endpoint."
}

variable "nsg_name" {
  type        = string
  default     = "nsg-fdai-ci-docker-wus3"
  description = "Existing CI runner NSG receiving a narrow TCP/443 outbound rule to the single sccache Private Endpoint IP."
}

variable "enable_private_endpoint" {
  type        = bool
  default     = true
  description = "Attach a Blob Private Endpoint + Private DNS Zone + narrow TCP/443 NSG rule to vnet_name (required when Azure Policy disables storage publicNetworkAccess)."
}

variable "contributor_principal_ids" {
  type        = list(string)
  default     = []
  description = "Optional extra Entra object IDs granted Storage Blob Data Contributor on the sccache container only."
}

variable "additional_tags" {
  type    = map(string)
  default = {}
}
