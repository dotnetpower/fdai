resource "azurerm_container_app_environment" "primary" {
  name                       = var.env_name
  location                   = var.location
  resource_group_name        = var.resource_group_name
  log_analytics_workspace_id = var.log_workspace_id
  # VNet integration for private-networking tenants: when a delegated infra
  # subnet is supplied the environment joins the VNet, so the app's Key Vault
  # references resolve the KV private endpoint. Null keeps the public (no-VNet)
  # environment used on an unrestricted tenant.
  infrastructure_subnet_id = var.infrastructure_subnet_id
  tags                     = var.tags

  workload_profile {
    name                  = "Consumption"
    workload_profile_type = "Consumption"
  }

  lifecycle {
    precondition {
      condition = (
        (trimspace(var.wara_assessment_cron_expression) == "") ==
        (length(var.wara_assessment_workload_ids) == 0)
      )
      error_message = "WARA schedule and workload ids must be configured or disabled together."
    }
    precondition {
      condition = (
        var.wara_assessment_cron_expression == "" ||
        (
          var.wara_assessment_run_slot_seconds == 3600 &&
          trimspace(var.wara_assessment_cron_expression) == "0 * * * *"
        ) ||
        (
          var.wara_assessment_run_slot_seconds == 86400 &&
          trimspace(var.wara_assessment_cron_expression) == "0 0 * * *"
        )
      )
      error_message = "WARA supports hourly '0 * * * *' with a 3600-second slot or daily '0 0 * * *' with an 86400-second slot."
    }
    precondition {
      condition = (
        var.wara_assessment_cron_expression == "" ||
        toset(keys(var.wara_assessment_workload_tags)) == toset(var.wara_assessment_workload_ids)
      )
      error_message = "WARA workload tag keys must exactly match workload ids; use an empty list for an untagged workload."
    }
  }
}

# ---------------------------------------------------------------------------
# Shared env-var map for every container / job running the fdai image.
#
# The image's entry point calls `default_container_from_env()` which
# refuses to boot when any required (non-secret) config env var is unset
# (see `EnvVarConfigProvider._ENV_VAR_MAP`). We reuse the same map on the
# core app AND the OOB / rule-watcher / dr-drill jobs so a scheduled
# replica does not crash-loop on `ConfigError` while the primary revision
# runs fine.
# ---------------------------------------------------------------------------
locals {
  core_job_name_prefix = var.core_job_name_prefix == "" ? var.core_app_name : var.core_job_name_prefix
  core_job_names = {
    analyzer     = length("${var.core_app_name}-analyzer") <= 32 ? "${var.core_app_name}-analyzer" : "${local.core_job_name_prefix}-analyzer"
    blueprint    = length("${var.core_app_name}-blueprint") <= 32 ? "${var.core_app_name}-blueprint" : "${local.core_job_name_prefix}-blueprint"
    canary       = length("${var.core_app_name}-canary") <= 32 ? "${var.core_app_name}-canary" : "${local.core_job_name_prefix}-canary"
    forecast     = length("${var.core_app_name}-forecast") <= 32 ? "${var.core_app_name}-forecast" : "${local.core_job_name_prefix}-forecast"
    inventory    = length("${var.core_app_name}-inventory") <= 32 ? "${var.core_app_name}-inventory" : "${local.core_job_name_prefix}-inventory"
    observation  = length("${var.core_app_name}-observation") <= 32 ? "${var.core_app_name}-observation" : "${local.core_job_name_prefix}-observation"
    ohl_evidence = length("${var.core_app_name}-ohl-evidence") <= 32 ? "${var.core_app_name}-ohl-evidence" : "${local.core_job_name_prefix}-ohl-evidence"
    scheduler    = length("${var.core_app_name}-scheduler") <= 32 ? "${var.core_app_name}-scheduler" : "${local.core_job_name_prefix}-scheduler"
    slo_burn     = length("${var.core_app_name}-slo-burn") <= 32 ? "${var.core_app_name}-slo-burn" : "${local.core_job_name_prefix}-slo-burn"
    wara         = length("${var.core_app_name}-wara") <= 32 ? "${var.core_app_name}-wara" : "${local.core_job_name_prefix}-wara"
  }
  core_config_env = {
    AZURE_SUBSCRIPTION_ID              = var.azure_subscription_id
    AZURE_RESOURCE_GROUP               = var.azure_resource_group
    AZURE_REGION                       = var.azure_region
    FDAI_RCA_AZURE_READER_CLIENT_ID    = var.rca_reader_identity_client_id
    KAFKA_BOOTSTRAP_SERVERS            = var.kafka_bootstrap_servers
    KAFKA_TOPIC_EVENTS                 = var.kafka_topic_events
    POSTGRES_HOST                      = var.postgres_host
    POSTGRES_DATABASE                  = var.postgres_database
    RUNTIME_ENV                        = var.runtime_env
    AUTONOMY_MODE_DEFAULT              = var.autonomy_mode_default
    FDAI_PRODUCT_PROFILE_JSON          = var.product_profile_json
    FDAI_STARTUP_KAFKA_SETTLE_SECONDS  = tostring(var.startup_kafka_settle_seconds)
    FDAI_STARTUP_PROBE_TIMEOUT_SECONDS = tostring(var.startup_probe_timeout_seconds)
    FDAI_STARTUP_PHASE_TIMEOUT_SECONDS = tostring(var.startup_phase_timeout_seconds)
  }

  # Optional env-vars: attached only when their upstream input is
  # non-empty so a fork opting out (leaving the default "") emits no
  # env entry at all. Merged into the containers below via
  # ``merge(local.core_config_env, local.optional_config_env)``.
  optional_config_env = merge(
    trimspace(var.development_authority_profile_json) == "" ? {} : {
      FDAI_FULL_AUTHORITY_DEVELOPMENT_PROFILE_JSON       = var.development_authority_profile_json
      FDAI_FULL_AUTHORITY_DEVELOPMENT_EXECUTOR_PRINCIPAL = var.development_authority_executor_principal
    },
    var.azure_tenant_id == "" ? {} : {
      AZURE_TENANT_ID = var.azure_tenant_id
    },
    var.monitor_workspace_customer_id == "" ? {} : {
      # Read by ``__main__._finalize_llm_bindings`` -> ``wire_azure_container``
      # to auto-bind ``AzureMonitorLogsMetricProvider`` in place of the
      # upstream ``NoopMetricProvider``. See
      # src/fdai/composition/wire_azure.py.
      FDAI_MONITOR_WORKSPACE_ID = var.monitor_workspace_customer_id
    },
    var.case_history_container_url == "" ? {} : {
      FDAI_CASE_HISTORY_CONTAINER_URL  = var.case_history_container_url
      FDAI_CASE_HISTORY_MI_CLIENT_ID   = var.case_history_identity_client_id
      FDAI_CASE_HISTORY_RETENTION_DAYS = tostring(var.case_history_retention_days)
      FDAI_CASE_HISTORY_DELETION_DAYS  = tostring(var.case_history_deletion_days)
    },
    var.prometheus_endpoint == "" ? {} : {
      # Read by the same helper to bind ``PrometheusMetricProvider`` as
      # the primary route (Prom-first, AML-fallback via
      # ``RoutedMetricProvider``). AKS Managed Prometheus over AAD
      # requires the audience below; self-hosted Prom leaves it empty.
      FDAI_PROMETHEUS_ENDPOINT = var.prometheus_endpoint
    },
    var.prometheus_audience == "" ? {} : {
      FDAI_PROMETHEUS_AUDIENCE = var.prometheus_audience
    },
    var.forecast_targets_json == "" ? {} : {
      FDAI_FORECAST_TARGETS_JSON = var.forecast_targets_json
    },
    var.vm_task_enabled ? {
      FDAI_VM_TASK_ENABLED     = "1"
      FDAI_VM_TASK_RUN_AS_USER = var.vm_task_run_as_user
      FDAI_VM_TASK_ROOT        = var.vm_task_root
    } : {},
    var.vm_task_enforce ? {
      FDAI_VM_TASK_ENFORCE = "1"
    } : {},
    var.email_endpoint == "" ? {} : {
      FDAI_EMAIL_ENDPOINT                 = var.email_endpoint
      FDAI_EMAIL_SENDER_ADDRESS           = var.email_sender_address
      FDAI_EMAIL_RECIPIENT_ADDRESSES_JSON = var.email_recipient_addresses_json
      FDAI_NOTIFICATION_MI_CLIENT_ID      = var.notification_identity_client_id
    },
    var.console_base_url == "" ? {} : {
      FDAI_CONSOLE_BASE_URL = var.console_base_url
    },
    var.dev_operations_gateway_url == "" ? {} : {
      FDAI_DEV_OPERATIONS_GATEWAY_URL      = var.dev_operations_gateway_url
      FDAI_DEV_OPERATIONS_GATEWAY_AUDIENCE = var.dev_operations_gateway_audience
    },
    var.operational_kafka_bootstrap_servers == "" ? {} : {
      FDAI_AUXILIARY_KAFKA_BOOTSTRAP_SERVERS = var.operational_kafka_bootstrap_servers
    },
    var.semantic_turn_request_topic == "" || var.semantic_turn_projection_topic == "" ? {} : {
      FDAI_SEMANTIC_TURN_REQUEST_TOPIC    = var.semantic_turn_request_topic
      FDAI_SEMANTIC_TURN_PROJECTION_TOPIC = var.semantic_turn_projection_topic
      FDAI_SEMANTIC_TURN_PHYSICAL_TOPIC   = var.semantic_turn_physical_topic
    },
    var.operating_model_topic == "" ? {} : {
      FDAI_OPERATING_MODEL_TOPIC = var.operating_model_topic
    },
    var.read_investigation_request_topic == "" ? {} : {
      FDAI_READ_INVESTIGATION_REQUEST_TOPIC = var.read_investigation_request_topic
    },
    var.isolated_executor_authority_cutover ? {
      FDAI_ISOLATED_EXECUTOR_AUTHORITY_CUTOVER = "1"
    } : {},
    var.mandatory_monitoring_enabled ? {
      FDAI_MANDATORY_MONITORING_ENABLED = "true"
      FDAI_MANDATORY_SCHEDULER_ENABLED  = var.mandatory_scheduler_enabled ? "true" : "false"
    } : {},
    trimspace(var.mandatory_policy_json) == "" ? {} : {
      FDAI_MANDATORY_POLICY_JSON = var.mandatory_policy_json
    },
    !var.mandatory_monitoring_enabled || trimspace(var.mandatory_workspace_ids) == "" ? {} : {
      # CSV of Log Analytics workspace customer ids (primary first) read in place by the observer.
      FDAI_MANDATORY_WORKSPACE_IDS = var.mandatory_workspace_ids
      FDAI_MANDATORY_LA_GROUP_SIZE = tostring(var.mandatory_la_group_size)
    },
    !var.mandatory_monitoring_enabled || trimspace(var.mandatory_alert_eventhub_bootstrap) == "" ? {} : {
      # Azure Monitor alert intake: Action Group -> Event Hub -> core over the Kafka endpoint.
      FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP = var.mandatory_alert_eventhub_bootstrap
      FDAI_MANDATORY_ALERT_EVENTHUB_TOPIC     = var.mandatory_alert_eventhub_topic
    },
  )
}

# Bounded compatibility placeholder for a future OOB probe entry point.
# Dedicated inventory, scheduler, analyzer, forecast, watcher, and canary Jobs
# own the implemented scheduled work. Keep this Job inert so the runtime image's
# long-running core entry point is never launched under a five-minute Job budget.
resource "azurerm_container_app_job" "oob" {
  count = var.enable_legacy_oob_job ? 1 : 0

  name                         = var.oob_job_name
  container_app_environment_id = azurerm_container_app_environment.primary.id
  resource_group_name          = var.resource_group_name
  location                     = var.location
  workload_profile_name        = "Consumption"
  replica_timeout_in_seconds   = 300
  replica_retry_limit          = 3

  identity {
    type         = "UserAssigned"
    identity_ids = concat([var.executor_identity_id], var.extra_identity_ids)
  }

  dynamic "registry" {
    for_each = var.acr_login_server == "" ? toset([]) : toset(["1"])
    content {
      server   = var.acr_login_server
      identity = var.executor_identity_id
    }
  }

  schedule_trigger_config {
    cron_expression          = "0 * * * *"
    replica_completion_count = 1
    parallelism              = 1
  }

  template {
    container {
      name   = "oob"
      image  = var.image
      cpu    = var.oob_cpu
      memory = var.oob_memory
      command = [
        "/bin/echo",
        "oob_job_reserved",
      ]

      # Same required config env vars as the core app - the OOB job runs
      # the same image and would crash-loop on `ConfigError` without them.
      # Optional adapter-wiring env vars are threaded through with the
      # same merge so the OOB job sees the same live-vs-noop bindings.
      dynamic "env" {
        for_each = merge(local.core_config_env, local.optional_config_env)
        content {
          name  = env.key
          value = env.value
        }
      }
    }
  }

  tags = var.tags
}
