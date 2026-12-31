# The digest has to be the same as in services_rs/core-control-plane/src/azure_log_observer/install_state_roles.rs.
mock_provider "azurerm" {}

override_resource {
  target = azurerm_role_assignment.deployer_data_owner
  values = {
    id                 = "/subscriptions/S/providers/Microsoft.Authorization/roleAssignments/A"
    role_definition_id = "/subscriptions/S/providers/Microsoft.Authorization/roleDefinitions/R"
  }
}

override_resource {
  target = azurerm_storage_account.case_history
  values = {
    id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.Storage/storageAccounts/stexample"
  }
}

run "the_owner_of_the_storage_is_a_proof" {
  command = apply
  module { source = "../../modules/storage/case-history" }
  variables {
    name                       = "stexample"
    resource_group_name        = "rg-example"
    location                   = "example-region"
    deployer_principal_id      = "P"
    runtime_principal_id       = "00000000-0000-0000-0000-000000000002"
    log_analytics_workspace_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.OperationalInsights/workspaces/log-example"
  }
  assert {
    condition     = output.installation_role_proofs == ["e3bcf3178de4838ae31c4813fcffafed"]
    error_message = "Terraform and Core must compute the same digest."
  }
}
