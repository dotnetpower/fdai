# Scheduled Jobs whose Python runner was removed must stay off, because no FDAI image can start
# them. Provider responses are synthetic; these plans call no Azure API.
# Run: terraform -chdir=infra test -filter=tests/jobs_without_runner.tftest.hcl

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

variables {
  region                     = "koreacentral"
  deploy_runner_principal_id = "00000000-0000-0000-0000-000000000001"
  tenant_id                  = "00000000-0000-0000-0000-000000000000"
  postgres_admin_login       = "fdaiadmin"
  postgres_admin_password    = "terraform-test-placeholder-value"
  operator_api_audience      = "00000000-0000-0000-0000-000000000002"
  core_image                 = "mcr.microsoft.com/example/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
}

run "jobs_without_a_runner_are_off_by_default" {
  command = plan

  assert {
    condition = alltrue([
      var.canary_cron_expression == "",
      var.rule_watcher_cron_expression == "",
      var.provider_schema_cron_expression == "",
      var.scheduler_tick_cron_expression == "",
      var.automation_blueprint_cron_expression == "",
      var.analyzer_tick_cron_expression == "",
      var.slo_burn_cron_expression == "",
      var.forecast_tick_cron_expression == "",
      var.browser_evidence_cleanup_cron_expression == "",
      var.operational_history_lifecycle_cron_expression == "",
      var.observation_campaign_cron_expression == "",
      var.wara_assessment_cron_expression == "",
      !var.dr_drill_enabled,
      !var.baseline_measurement_enabled,
      !var.pattern_growth_measurement_enabled,
      !var.operational_promotion_measurement_enabled,
    ])
    error_message = "A Job without a runner must not be scheduled by default."
  }

  assert {
    condition     = var.inventory_cron_expression == "*/5 * * * *"
    error_message = "The inventory Job has a Rust runner and must stay scheduled by default."
  }

  assert {
    condition = (
      length(azurerm_container_app_job.provider_schema) == 0 &&
      length(azurerm_container_app_job.operational_history_lifecycle) == 0 &&
      module.compute.canary_job_name == "" &&
      module.compute.rule_watcher_job_name == null &&
      module.compute.observation_campaign_job_id == null &&
      length(module.measurement_runners) == 0
    )
    error_message = "A default plan must not create a Job that no image can start."
  }

  assert {
    condition     = module.compute.inventory_job_name != ""
    error_message = "A default plan must create the inventory Job."
  }

  assert {
    condition     = length(module.operational_history_storage) == 1
    error_message = "Turning the lifecycle Job off must not remove the operational-history archive."
  }
}

run "enabling_a_job_without_a_runner_is_rejected" {
  command = plan

  variables {
    enable_llm                                    = true
    canary_cron_expression                        = "0 * * * *"
    rule_watcher_cron_expression                  = "0 * * * *"
    provider_schema_cron_expression               = "0 * * * *"
    scheduler_tick_cron_expression                = "0 * * * *"
    automation_blueprint_cron_expression          = "0 * * * *"
    analyzer_tick_cron_expression                 = "0 * * * *"
    slo_burn_cron_expression                      = "0 * * * *"
    forecast_tick_cron_expression                 = "0 * * * *"
    browser_evidence_cleanup_cron_expression      = "0 * * * *"
    operational_history_lifecycle_cron_expression = "0 * * * *"
    observation_campaign_cron_expression          = "0 * * * *"
    wara_assessment_cron_expression               = "0 * * * *"
    dr_drill_enabled                              = true
    baseline_measurement_enabled                  = true
    pattern_growth_measurement_enabled            = true
    operational_promotion_measurement_enabled     = true
  }

  expect_failures = [
    var.canary_cron_expression,
    var.rule_watcher_cron_expression,
    var.provider_schema_cron_expression,
    var.scheduler_tick_cron_expression,
    var.automation_blueprint_cron_expression,
    var.analyzer_tick_cron_expression,
    var.slo_burn_cron_expression,
    var.forecast_tick_cron_expression,
    var.browser_evidence_cleanup_cron_expression,
    var.operational_history_lifecycle_cron_expression,
    var.observation_campaign_cron_expression,
    var.wara_assessment_cron_expression,
    var.dr_drill_enabled,
    var.baseline_measurement_enabled,
    var.pattern_growth_measurement_enabled,
    var.operational_promotion_measurement_enabled,
  ]
}
