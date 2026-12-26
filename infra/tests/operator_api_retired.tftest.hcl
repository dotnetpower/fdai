# The Operator API module needs a removed Python migration program, so it must reject every plan.
# Provider responses are synthetic; this plan calls no Azure API.
# Run: terraform -chdir=infra test -filter=tests/operator_api_retired.tftest.hcl

mock_provider "azapi" {}
mock_provider "azurerm" {}

run "reject_removed_python_programs" {
  command = plan

  module {
    source = "./modules/operator-api/container-app"
  }

  variables {
    name                                      = "ca-fdai-operator-api"
    migrate_job_name                          = "caj-fdai-migrate"
    catalog_job_name                          = "caj-fdai-catalog"
    container_app_environment_id              = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.App/managedEnvironments/cae-fdai"
    location                                  = "koreacentral"
    resource_group_name                       = "rg-fdai"
    image                                     = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    catalog_image                             = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    operator_api_identity_id                  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-operator"
    operator_api_identity_client_id           = "operator-client"
    command_api_identity_id                   = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-command"
    command_api_identity_client_id            = "command-client"
    teams_workflow_binding_identity_id        = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-teams"
    teams_workflow_binding_identity_client_id = "teams-client"
    teams_workflow_binding_secret_name        = "teams-workflow-binding"
    teams_workflow_binding_vault_url          = "https://vault.example.com/"
    product_profile_json                      = "{}"
    state_store_dsn_secret_id                 = "https://vault.example.com/secrets/state-store-dsn"
    cost_pseudonym_key_secret_id              = "https://example.vault.azure.net/secrets/cost-pseudonym-key"
    entra_tenant_id                           = "00000000-0000-0000-0000-000000000000"
    api_audience                              = "00000000-0000-0000-0000-000000000000"
    rbac_readers_group_id                     = "00000000-0000-0000-0000-000000000000"
    rbac_contributors_group_id                = "00000000-0000-0000-0000-000000000000"
    rbac_approvers_group_id                   = "00000000-0000-0000-0000-000000000000"
    rbac_owners_group_id                      = "00000000-0000-0000-0000-000000000000"
    rbac_break_glass_group_id                 = "00000000-0000-0000-0000-000000000000"
    stewardship_maintainers                   = "maintainer"
    stewardship_agent_bindings                = {}
    stewardship_audit_interval_seconds        = 3600
    azure_subscription_id                     = "00000000-0000-0000-0000-000000000000"
    azure_resource_group                      = "rg-fdai"
    executor_principal_id                     = "00000000-0000-0000-0000-000000000000"
    executor_event_role_definition_id         = "role-event"
    executor_secret_role_definition_id        = "role-secret"
  }

  expect_failures = [azurerm_container_app_job.migrate]
}
