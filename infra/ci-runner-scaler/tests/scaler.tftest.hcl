mock_provider "azurerm" {
  mock_data "azurerm_resource_group" {
    defaults = { id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example" }
  }
  mock_data "azurerm_nat_gateway" {
    defaults = { id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.Network/natGateways/ng-example" }
  }
}

variables {
  subscription_id     = "00000000-0000-0000-0000-000000000000"
  resource_group_name = "rg-example"
  location            = "westus3"
  name                = "example"
  github_repository   = "example-owner/example-repository"
}

run "power_only_identity" {
  command = plan
  assert {
    condition = alltrue([
      for action in azurerm_role_definition.power.permissions[0].actions :
      endswith(action, "/read") || contains(["Microsoft.Compute/virtualMachines/start/action", "Microsoft.Compute/virtualMachines/deallocate/action"], action)
    ])
    error_message = "The scaler may only read, start, and deallocate VMs."
  }
}

run "only_main_branch_workflows_may_sign_in" {
  command = plan
  assert {
    condition     = azurerm_federated_identity_credential.main_branch.subject == "repo:example-owner/example-repository:ref:refs/heads/main"
    error_message = "Pull requests must not be able to use the scaler identity."
  }
}

run "passes_never_overlap" {
  command = plan
  assert {
    condition     = azurerm_container_app_job.scaler.schedule_trigger_config[0].cron_expression == "*/5 * * * *" && azurerm_container_app_job.scaler.replica_timeout_in_seconds < 300 && azurerm_container_app_job.scaler.schedule_trigger_config[0].parallelism == 1
    error_message = "One pass must finish before the next five-minute pass."
  }
}

run "rejects_floating_image" {
  command = plan
  variables { image = "mcr.microsoft.com/azure-cli:latest" }
  expect_failures = [var.image]
}
