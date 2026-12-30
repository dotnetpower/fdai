# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Deception & Canary Honeytoken Tripwires (zero-false-positive zero-day intrusion detection).
# Any read of these decoy artifacts signals confirmed unauthorized reconnaissance or compromise.

variable "key_vault_id" {
  description = "Target Key Vault resource ID where the canary decoy secret is planted."
  type        = string
}

variable "storage_account_name" {
  description = "Target Storage Account name for the decoy honeytoken blob."
  type        = string
}

variable "storage_container_name" {
  description = "Private container name for the canary decoy blob."
  type        = string
}

variable "canary_secret_name" {
  description = "Attractive decoy secret name never referenced by legitimate workloads."
  type        = string
  default     = "canary-decoy-prod-master-key"
}

resource "random_password" "canary_secret_value" {
  length           = 40
  special          = true
  override_special = "-_"
}

resource "azurerm_key_vault_secret" "canary_secret" {
  name         = var.canary_secret_name
  value        = random_password.canary_secret_value.result
  key_vault_id = var.key_vault_id
  content_type = "text/plain"

  tags = {
    "fdai:deception" = "honeytoken"
  }
}

resource "azurerm_storage_blob" "honeytoken_tfstate" {
  name                   = "canary-decoy-terraform.tfstate"
  storage_account_name   = var.storage_account_name
  storage_container_name = var.storage_container_name
  type                   = "Block"
  source_content         = "{\"version\":4,\"serial\":1,\"note\":\"fdai-honeytoken-decoy\"}"
}
