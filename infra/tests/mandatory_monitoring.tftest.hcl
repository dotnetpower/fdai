# Config contract: mandatory monitoring wires the Event Hub alert intake end to end
# (hub, receive-only role, core env, Action Group receivers) and stays under the alert quota.
# Every identifier below is synthetic.
#
# Run: terraform -chdir=infra test -filter=tests/mandatory_monitoring.tftest.hcl

mock_provider "azapi" {}
mock_provider "azurerm" {}
mock_provider "archive" {}

override_data {
  target = data.azurerm_client_config.current
  values = {
    subscription_id = "00000000-0000-0000-0000-000000000000"
    tenant_id       = "00000000-0000-0000-0000-000000000000"
    object_id       = "00000000-0000-0000-0000-000000000001"
  }
}

# Monitoring derives its alert and diagnostic keys from these ids, so they must be known at plan time.
override_module {
  target = module.log_analytics
  outputs = {
    workspace_id          = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.OperationalInsights/workspaces/law-fdai"
    workspace_name        = "law-fdai"
    workspace_customer_id = "00000000-0000-0000-0000-000000000002"
  }
}

override_module {
  target = module.key_vault
  outputs = {
    id                          = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.KeyVault/vaults/kv-fdai"
    name                        = "kv-fdai"
    uri                         = "https://kv-fdai.vault.azure.net/"
    executor_role_definition_id = "/subscriptions/00000000-0000-0000-0000-000000000000/providers/Microsoft.Authorization/roleDefinitions/00000000-0000-0000-0000-000000000003"
  }
}

override_module {
  target = module.state_store
  outputs = {
    id              = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.DBforPostgreSQL/flexibleServers/psql-fdai"
    name            = "psql-fdai"
    fqdn            = "psql-fdai.example.invalid"
    database_name   = "fdai"
    application_dsn = "postgresql://fdai.example.invalid/fdai"
  }
}

override_resource {
  target          = module.event_bus.azurerm_eventhub_namespace.primary
  override_during = plan
  values = {
    id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai"
  }
}

override_resource {
  target          = azurerm_application_insights.core
  override_during = plan
  values = {
    connection_string = "InstrumentationKey=00000000-0000-0000-0000-000000000004;IngestionEndpoint=https://koreacentral-0.in.applicationinsights.azure.com/;LiveEndpoint=https://koreacentral.livediagnostics.monitor.azure.com/"
  }
}

variables {
  region                     = "koreacentral"
  deploy_runner_principal_id = "00000000-0000-0000-0000-000000000001"
  tenant_id                  = "00000000-0000-0000-0000-000000000000"
  postgres_admin_login       = "fdaiadmin"
  postgres_admin_password    = "terraform-test-placeholder-value"
  core_image                 = "mcr.microsoft.com/example/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"

  enable_monitoring              = true
  enable_mandatory_35_monitoring = true
}

run "event_hub_intake_opt_in" {
  command = plan

  variables {
    enable_mandatory_alert_eventhub_intake = true
  }

  assert {
    condition = (
      length(azurerm_role_assignment.mandatory_alert_eventhub_receiver) == 1 &&
      azurerm_role_assignment.mandatory_alert_eventhub_receiver[0].role_definition_name == "Azure Event Hubs Data Receiver" &&
      !contains(keys(azurerm_role_assignment.executor_eventhubs_data_owner), "mandatory-alerts")
    )
    error_message = "Core must hold only Data Receiver on the mandatory alert hub, never Data Owner."
  }

  assert {
    condition = (
      length(azurerm_role_assignment.mandatory_alert_eventhub_sender) == 1 &&
      azurerm_role_assignment.mandatory_alert_eventhub_sender[0].role_definition_name == "Azure Event Hubs Data Sender"
    )
    error_message = "The intake Action Group identity needs Data Sender on the alert hub."
  }

  assert {
    condition = (
      endswith(output.mandatory_monitoring_core_service_config.alert_eventhub_bootstrap, ".servicebus.windows.net:9093") &&
      output.mandatory_monitoring_core_service_config.alert_eventhub_topic == "mandatory-alerts"
    )
    error_message = "The standalone core service config must carry the Event Hub intake."
  }

  assert {
    condition = (
      !output.mandatory_35_monitoring.fdai_webhook_only_configured &&
      output.mandatory_35_monitoring.alert_intake_modes == tolist(["event_hub"]) &&
      output.mandatory_35_monitoring.activity_log_alert_count < 50
    )
    error_message = "An unverified Event Hub intake must not replace the primary group, and native rules must stay below 50."
  }

  assert {
    condition = (
      anytrue([for w in output.mandatory_35_monitoring_readiness_warnings : strcontains(w, "Event Hub delivery to 'mandatory-alerts' is not proven")]) &&
      !anytrue([for w in output.mandatory_35_monitoring_readiness_warnings : strcontains(w, "no FDAI alert intake is configured")]) &&
      anytrue([for w in output.mandatory_35_monitoring_readiness_warnings : strcontains(w, "deploys ${output.mandatory_35_monitoring.activity_log_alert_count} rules")])
    )
    error_message = "Readiness warnings must match the configured intake and the real rule count."
  }
}

run "event_hub_intake_is_off_by_default" {
  command = plan

  assert {
    condition = (
      length(azurerm_role_assignment.mandatory_alert_eventhub_receiver) == 0 &&
      length(azurerm_role_assignment.mandatory_alert_eventhub_sender) == 0 &&
      output.mandatory_monitoring_core_service_config.alert_eventhub_bootstrap == "" &&
      !output.mandatory_35_monitoring.fdai_webhook_only_configured &&
      length(output.mandatory_35_monitoring.alert_intake_modes) == 0 &&
      anytrue([for w in output.mandatory_35_monitoring_readiness_warnings : strcontains(w, "no FDAI alert intake is configured")])
    )
    error_message = "By default there is no hub wiring and the primary Action Group fallback is reported."
  }
}

run "no_intake_without_mandatory_monitoring" {
  command = plan

  variables {
    enable_mandatory_35_monitoring = false
  }

  assert {
    condition = (
      length(azurerm_role_assignment.mandatory_alert_eventhub_receiver) == 0 &&
      length(azurerm_role_assignment.mandatory_alert_eventhub_sender) == 0 &&
      length(module.mandatory_activity_log_alerts) == 0 &&
      output.mandatory_35_monitoring == null
    )
    error_message = "Without mandatory monitoring no alert hub role, native rule, or summary may be planned."
  }
}

# Decision (#3413): the baseline stays opt-in, because it creates billable alert rules that count
# against the subscription's alert quota. The plan output must say that it is off.
run "disabled_by_default_and_reported_in_the_plan" {
  command = plan

  variables {
    enable_mandatory_35_monitoring = null
  }

  assert {
    condition = (
      var.enable_mandatory_35_monitoring == false &&
      output.mandatory_35_monitoring == null &&
      !output.mandatory_monitoring_core_service_config.enabled &&
      !output.mandatory_monitoring_core_service_config.scheduler_enabled &&
      anytrue([for w in output.mandatory_35_monitoring_readiness_warnings : startswith(w, "BLOCKER [all]: enable_mandatory_35_monitoring=false")])
    )
    error_message = "Mandatory monitoring is off by default, and the plan output must report it."
  }
}

# ex-11 enforces a paid Defender plan only after its cost opt-in.
run "defender_plans_without_cost_opt_in_stay_in_review" {
  command = plan

  assert {
    condition = (
      jsondecode(output.mandatory_monitoring_core_service_config.policy_json).cost_review_defender_plans == ["AppServices", "AI"]
    )
    error_message = "Both paid Defender plans must wait for a cost decision by default."
  }
}

run "defender_plan_cost_opt_in_is_enforced" {
  command = plan

  variables {
    enable_defender_appservices_plan = true
  }

  assert {
    condition = (
      jsondecode(output.mandatory_monitoring_core_service_config.policy_json).cost_review_defender_plans == ["AI"]
    )
    error_message = "An opted-in Defender plan must leave the cost review list so ex-11 enforces it."
  }
}

run "policy_inputs_reach_the_observer" {
  command = plan

  variables {
    mandatory_allowed_disk_export_callers        = ["backup@example.invalid"]
    mandatory_approved_high_cost_compute_callers = ["ml@example.invalid"]
    mandatory_min_log_retention_days             = 90
    mandatory_mass_delete_threshold_10m          = 50
  }

  assert {
    condition = (
      strcontains(output.mandatory_monitoring_core_service_config.policy_json, "backup@example.invalid") &&
      strcontains(output.mandatory_monitoring_core_service_config.policy_json, "ml@example.invalid") &&
      strcontains(output.mandatory_monitoring_core_service_config.policy_json, ":90") &&
      strcontains(output.mandatory_monitoring_core_service_config.policy_json, ":50")
    )
    error_message = "New allowlists and thresholds must be part of FDAI_MANDATORY_POLICY_JSON."
  }
}

# The allow list holds the installation's own full host names, never a suffix that strangers share.
run "outbound_allow_list_names_only_this_installation" {
  command = plan

  variables {
    enable_case_history              = true
    mandatory_allowed_egress_domains = ["API.example.com"]
  }

  assert {
    condition = alltrue([
      for host in [
        "api.example.com",
        "${local.key_vault_name}.vault.azure.net",
        "${local.resolved_acr_name}.azurecr.io",
        "${module.case_history_storage[0].name}.blob.core.windows.net",
        "${module.event_bus.namespace_name}.servicebus.windows.net",
        "koreacentral-0.in.applicationinsights.azure.com",
        "00000000-0000-0000-0000-000000000002.ods.opinsights.azure.com",
      ] : contains(jsondecode(output.mandatory_monitoring_core_service_config.policy_json).allowed_egress_destinations, lower(host))
    ])
    error_message = "FDAI's own services must not raise outbound traffic alerts."
  }

  assert {
    condition = length(setintersection(
      toset(local.mandatory_allowed_egress_hosts),
      toset([
        "azure.com", "microsoft.com", "windows.net", "azure.net", "core.windows.net", "blob.core.windows.net",
        "vault.azure.net", "azurecr.io", "servicebus.windows.net", "openai.azure.com", "database.azure.com",
      ])
    )) == 0
    error_message = "A shared suffix would hide a transfer to the storage account or service of a stranger."
  }
}

run "outbound_defaults_have_no_shared_suffix" {
  command = plan

  assert {
    condition     = var.mandatory_allowed_egress_domains == tolist(["graph.microsoft.com"])
    error_message = "The default must stay narrow."
  }
}
