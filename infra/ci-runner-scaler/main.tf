# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

locals {
  tags = merge({
    "fdai:managed"    = "true"
    "fdai:workload"   = "ci"
    "fdai:env"        = "dev"
    "fdai:layer"      = "ci-runner-scaler"
    "fdai:managed-by" = "terraform"
    "fdai:vertical"   = "shared"
  }, var.additional_tags)
}

data "azurerm_resource_group" "ci" {
  name = var.resource_group_name
}

data "azurerm_nat_gateway" "ci" {
  name                = "ng-${var.name}"
  resource_group_name = data.azurerm_resource_group.ci.name
}

# The dedicated NAT address gives anonymous GitHub reads their own hourly budget.
resource "azurerm_subnet" "scaler" {
  name                            = "snet-ci-scaler"
  resource_group_name             = data.azurerm_resource_group.ci.name
  virtual_network_name            = "vnet-${var.name}"
  address_prefixes                = [var.subnet_prefix]
  default_outbound_access_enabled = false

  delegation {
    name = "container-apps"
    service_delegation {
      name    = "Microsoft.App/environments"
      actions = ["Microsoft.Network/virtualNetworks/subnets/join/action"]
    }
  }
}

resource "azurerm_subnet_nat_gateway_association" "scaler" {
  subnet_id      = azurerm_subnet.scaler.id
  nat_gateway_id = data.azurerm_nat_gateway.ci.id
}

resource "azurerm_user_assigned_identity" "scaler" {
  name                = "id-${var.name}-scaler"
  resource_group_name = data.azurerm_resource_group.ci.name
  location            = var.location
  tags                = local.tags
}

# Power state only: this identity cannot create, change, delete, or run commands on a VM.
resource "azurerm_role_definition" "power" {
  name        = "FDAI CI runner power operator (${var.resource_group_name})"
  scope       = data.azurerm_resource_group.ci.id
  description = "Read, start, and deallocate CI runner VMs."

  permissions {
    actions = [
      "Microsoft.Compute/virtualMachines/read",
      "Microsoft.Compute/virtualMachines/instanceView/read",
      "Microsoft.Compute/virtualMachines/start/action",
      "Microsoft.Compute/virtualMachines/deallocate/action",
    ]
  }

  assignable_scopes = [data.azurerm_resource_group.ci.id]
}

resource "azurerm_role_assignment" "power" {
  scope                            = data.azurerm_resource_group.ci.id
  role_definition_id               = azurerm_role_definition.power.role_definition_resource_id
  principal_id                     = azurerm_user_assigned_identity.scaler.principal_id
  skip_service_principal_aad_check = true
}

# Lets .github/workflows/ci-runner-demand.yml start demand VMs when a run is requested. GitHub issues
# this subject only to workflow code on the main branch, never to a pull request.
resource "azurerm_federated_identity_credential" "main_branch" {
  name      = "github-main"
  parent_id = azurerm_user_assigned_identity.scaler.id
  audience  = ["api://AzureADTokenExchange"]
  issuer    = "https://token.actions.githubusercontent.com"
  subject   = "repo:${var.github_repository}:ref:refs/heads/main"
}

resource "azurerm_container_app_environment" "scaler" {
  name                               = "cae-${var.name}-scaler"
  resource_group_name                = data.azurerm_resource_group.ci.name
  location                           = var.location
  infrastructure_subnet_id           = azurerm_subnet.scaler.id
  infrastructure_resource_group_name = "${var.resource_group_name}-scaler-managed"
  internal_load_balancer_enabled     = true
  tags                               = local.tags

  workload_profile {
    name                  = "Consumption"
    workload_profile_type = "Consumption"
  }

  depends_on = [azurerm_subnet_nat_gateway_association.scaler]
}

resource "azurerm_container_app_job" "scaler" {
  name                         = "caj-ci-runner-scaler"
  resource_group_name          = data.azurerm_resource_group.ci.name
  location                     = var.location
  container_app_environment_id = azurerm_container_app_environment.scaler.id
  workload_profile_name        = "Consumption"
  # Shorter than the schedule interval, so two passes never overlap.
  replica_timeout_in_seconds = 285
  replica_retry_limit        = 0
  tags                       = local.tags

  identity {
    type         = "UserAssigned"
    identity_ids = [azurerm_user_assigned_identity.scaler.id]
  }

  schedule_trigger_config {
    cron_expression          = "*/5 * * * *"
    parallelism              = 1
    replica_completion_count = 1
  }

  template {
    container {
      name    = "scaler"
      image   = var.image
      cpu     = 0.5
      memory  = "1Gi"
      command = ["/bin/bash", "-c"]
      args = [join("\n", [
        "az login --identity --client-id \"$AZURE_CLIENT_ID\" --only-show-errors -o none || exit 1",
        file("${path.module}/reconcile.sh"),
      ])]

      env {
        name  = "AZURE_CLIENT_ID"
        value = azurerm_user_assigned_identity.scaler.client_id
      }
      env {
        name  = "RESOURCE_GROUP"
        value = data.azurerm_resource_group.ci.name
      }
      env {
        name  = "GITHUB_REPOSITORY"
        value = var.github_repository
      }
      env {
        name  = "RUNNER_LABEL"
        value = var.runner_label
      }
      env {
        name  = "WORKFLOW_PATHS"
        value = join(",", var.workflow_paths)
      }
    }
  }

  depends_on = [azurerm_role_assignment.power]
}
