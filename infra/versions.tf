# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Terraform + provider version pinning. Lock file lives next to this file
# once `terraform init` has been run in the target environment.

terraform {
  required_version = ">= 1.9"

  required_providers {
    archive = {
      source  = "hashicorp/archive"
      version = "~> 2.7"
    }
    azapi = {
      source  = "Azure/azapi"
      version = "~> 2.0"
    }
    azurerm = {
      source  = "hashicorp/azurerm"
      version = "~> 4.14"
    }
    random = {
      source  = "hashicorp/random"
      version = "~> 3.7"
    }
  }
}

# Used only for ARM shapes azurerm cannot express (Activity Log Alert anyOf conditions). It reads the
# same ARM_* / Azure CLI credentials as azurerm; provider registration stays an explicit prerequisite.
provider "azapi" {
  skip_provider_registration = true
  enable_preflight           = false
}

provider "azurerm" {
  resource_provider_registrations = "none"
  storage_use_azuread             = true

  features {
    cognitive_account {
      purge_soft_delete_on_destroy = true
    }

    key_vault {
      purge_soft_delete_on_destroy    = true
      recover_soft_deleted_key_vaults = true
    }

    log_analytics_workspace {
      permanently_delete_on_destroy = true
    }

    resource_group {
      prevent_deletion_if_contains_resources = false
    }
  }
}
