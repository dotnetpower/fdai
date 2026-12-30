# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

terraform {
  required_version = ">= 1.9.0"

  required_providers {
    azurerm = {
      source  = "hashicorp/azurerm"
      version = "~> 4.14"
    }
  }
}

provider "azurerm" {
  subscription_id = var.subscription_id

  features {}
}
