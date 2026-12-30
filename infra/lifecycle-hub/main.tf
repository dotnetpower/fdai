# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

terraform {
  required_version = ">= 1.9, < 2.0"
  backend "local" {}
  required_providers {
    azurerm = { source = "hashicorp/azurerm", version = "~> 4.0" }
  }
}

provider "azurerm" {
  features {}
  subscription_id                 = var.subscription_id
  resource_provider_registrations = "none"
}

module "hub" {
  source                    = "../modules/hub-service"
  kind                      = "target"
  prefix                    = var.prefix
  resource_group_name       = var.resource_group_name
  tenant_id                 = var.tenant_id
  location                  = var.location
  tags                      = var.tags
  network                   = var.network
  database_admin            = var.database_admin
  database                  = var.database
  log_retention_days        = var.log_retention_days
  registry                  = var.registry
  image                     = var.image
  app_image                 = var.app_image
  ingress_cidrs             = var.ingress_cidrs
  custom_domain             = var.custom_domain
  replicas                  = var.replicas
  operator_auth             = var.operator_auth
  installation_console_urls = var.installation_console_urls
  catalog                   = var.catalog
  enable_apps               = var.enable_apps
  enable_bootstrap_job      = var.enable_bootstrap_job
  enable_migration_jobs     = var.enable_migration_jobs
  secret_versions           = var.secret_versions
}

output "deployment" {
  value = module.hub.deployment
}
output "bootstrap_job" {
  value = module.hub.bootstrap_job
}
