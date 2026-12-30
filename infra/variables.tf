# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# -----------------------------------------------------------------------
# Workload identity + naming
# -----------------------------------------------------------------------

variable "workload" {
  description = "Workload token used in every resource name. Fixed to 'fdai' by generic-scope.instructions.md; no customer identifier."
  type        = string
  default     = "fdai"
}

variable "env" {
  description = "Environment suffix appended after the workload token (e.g. 'dev', 'staging', 'prod'). Empty string yields the day-zero unqualified names."
  type        = string
  default     = ""

  validation {
    condition     = can(regex("^(|dev|staging|prod)$", var.env))
    error_message = "env must be one of: '', 'dev', 'staging', 'prod'."
  }
}

variable "deploy_runner_principal_id" {
  description = "Authenticated Terraform deployment principal: the stable UAMI for protected deployments, or the verified Azure CLI user for the isolated public dev path. Never the runtime Executor identity."
  type        = string

  validation {
    condition     = can(regex("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$", var.deploy_runner_principal_id))
    error_message = "deploy_runner_principal_id must be a GUID."
  }
}

variable "enable_dev_operations_gateway" {
  description = "Provision the development-only Azure Functions operations gateway. Requires env=dev and private networking, both enforced in production-gates.tf. NOTE: the function app terminates a PUBLIC inbound endpoint - a developer has to reach it - so this is not usable on a closed network and must stay false there."
  type        = bool
  default     = false
}

variable "enable_fdai_iam_permission_groups" {
  description = "Provision the three pre-defined FDAI Azure IAM custom roles (FDAI Reader, FDAI Operator, FDAI Contributor) and replace legacy built-in Contributor roles on devgw-executor."
  type        = bool
  default     = false
}

variable "fdai_iam_role_definition_scope" {
  description = "Optional ARM scope for the three FDAI custom roles. Empty defaults to the current subscription; supply a management group ARM scope for multi-subscription setups."
  type        = string
  default     = ""
}

variable "fdai_iam_binding_mode" {
  description = "Managed Identity binding mode for FDAI IAM permission groups: direct (default, no Entra setup) or entra_group (opt-in)."
  type        = string
  default     = "direct"

  validation {
    condition     = contains(["direct", "entra_group"], var.fdai_iam_binding_mode)
    error_message = "fdai_iam_binding_mode must be direct or entra_group."
  }
}

variable "dev_gateway_executor_iam_group" {
  description = "FDAI IAM permission group assigned to devgw-executor when enable_fdai_iam_permission_groups is true: operator (recommended) or contributor (dedicated dev/test RG only)."
  type        = string
  default     = "operator"

  validation {
    condition     = contains(["operator", "contributor"], var.dev_gateway_executor_iam_group)
    error_message = "dev_gateway_executor_iam_group must be operator or contributor."
  }
}

variable "enable_ohl_scale_out_evidence_target" {
  description = "Provision one development-only VMSS dedicated to protected-runner OHL scale-out evidence. Requires the dev operations gateway and private networking."
  type        = bool
  default     = false
}

variable "postgres_sku_name" {
  description = "PostgreSQL Flexible Server SKU. The default uses the selected region catalog's General Purpose recommendation."
  type        = string
  default     = "GP_Standard_D4ads_v5"

  validation {
    condition = contains([
      "B_Standard_B1ms",
      "B_Standard_B2s",
      "B_Standard_B2ms",
      "GP_Standard_D2ds_v5",
      "GP_Standard_D4ds_v5",
      "GP_Standard_D4ads_v5",
    ], var.postgres_sku_name)
    error_message = "postgres_sku_name must be a supported PostgreSQL Flexible Server SKU."
  }
}

variable "enable_operational_evidence_verifier" {
  description = "Provision the dedicated non-executor identity used by the independent operational evidence verifier. The workload remains opt-in and disabled by default."
  type        = bool
  default     = false
}

variable "ohl_scale_out_evidence_ssh_public_key" {
  description = "Non-secret SSH public key required by Azure for the OHL evidence VMSS model. Supply only when enable_ohl_scale_out_evidence_target is true."
  type        = string
  default     = ""
}

variable "ohl_scale_out_evidence_image_version" {
  description = "Exact region-available Canonical Jammy Gen2 image version for the OHL evidence VMSS. Supply only when enable_ohl_scale_out_evidence_target is true; mutable 'latest' is not accepted."
  type        = string
  default     = ""
}

variable "ohl_scale_out_evidence_campaign_id" {
  description = "Retry-stable non-secret campaign id used by the OHL proposal Job. Supply only when enable_ohl_scale_out_evidence_target is true."
  type        = string
  default     = ""
}

variable "ohl_scale_out_evidence_initiator_principal_id" {
  description = "Entra object id of the human who initiates the OHL proposal. Supply only when enable_ohl_scale_out_evidence_target is true; the approver must remain distinct."
  type        = string
  default     = ""
}

variable "dev_operations_gateway_private_probes_json" {
  description = "Server-owned private probe aliases as JSON. Values contain HTTPS url, managed-identity audience, and optional result_contract."
  type        = string
  default     = "{}"

  validation {
    condition     = can(jsondecode(var.dev_operations_gateway_private_probes_json))
    error_message = "dev_operations_gateway_private_probes_json must be valid JSON."
  }
}

variable "region" {
  description = "Azure region for every resource in the RG (e.g. 'koreacentral', 'westeurope')."
  type        = string
}

variable "region_short" {
  description = "Region short-name used in name suffixes when env is set (e.g. 'krc', 'weu')."
  type        = string
  default     = ""
}

# -----------------------------------------------------------------------
# Tenant + sensitive inputs (from tfvars, never committed)
# -----------------------------------------------------------------------

variable "tenant_id" {
  description = "Entra tenant id for AAD auth on Postgres. Not committed; supplied via tfvars."
  type        = string
}

variable "postgres_admin_login" {
  description = "Postgres Flexible Server administrator login. Supplied via tfvars only."
  type        = string
  sensitive   = true

  validation {
    # Azure Postgres Flex rejects short logins and the reserved 'azure_superuser'
    # / 'admin' / 'root' family; catch the obvious bad values before an apply.
    condition     = length(var.postgres_admin_login) >= 4 && !contains(["admin", "root", "postgres", "azure_superuser"], lower(var.postgres_admin_login))
    error_message = "postgres_admin_login must be at least 4 chars and not one of admin / root / postgres / azure_superuser."
  }
}

variable "postgres_admin_password" {
  description = "Postgres Flexible Server administrator password. Supply through the existing protected input path, or leave null when generate_initial_postgres_password is enabled."
  type        = string
  default     = null
  sensitive   = true

  validation {
    # Reject the tfvars.example placeholder and obvious short strings; this is
    # not a strength policy (Azure enforces its own), just a guard against a
    # 'forgot to replace SET-ME-VIA-VAULT' apply that would 500-error midway.
    condition = var.generate_initial_postgres_password ? var.postgres_admin_password == null : try(
      length(var.postgres_admin_password) >= 12 && var.postgres_admin_password != "SET-ME-VIA-VAULT",
      false,
    )
    error_message = "Supply postgres_admin_password with at least 12 characters, replacing the tfvars.example placeholder, or enable generate_initial_postgres_password and leave postgres_admin_password null. Both inputs are not allowed."
  }
}

variable "generate_initial_postgres_password" {
  description = "Opt in to persistent initial PostgreSQL password generation during an approved private-host Terraform apply. Intended for fresh deployments; enabling on an existing server is a separately approved credential change, not a migration bypass."
  type        = bool
  default     = false
  nullable    = false
}

# -----------------------------------------------------------------------
# Compute image reference
# -----------------------------------------------------------------------

variable "core_image" {
  description = <<-EOT
    FDAI container image reference for the core control-plane app. Supply an
    image built from this repository's Dockerfile. The supply-chain workflow
    publishes `ghcr.io/<owner>/<repo>:sha-<commit>` and records its digest.
    Production requires the digest form; a commit tag is acceptable in dev.
  EOT
  type        = string

  validation {
    condition = (
      trimspace(var.core_image) != "" &&
      !strcontains(lower(var.core_image), "mcr.microsoft.com/azure-cli") &&
      !startswith(lower(var.core_image), "replace")
    )
    error_message = "core_image must reference an FDAI runtime image, not azure-cli or a REPLACE placeholder."
  }
}

variable "enable_legacy_oob_job" {
  description = "Keep the inert legacy out-of-band compatibility Job. Disable it during public bootstrap before the deployment-owned image exists."
  type        = bool
  default     = true
}

variable "canary_cron_expression" {
  description = "Full-loop canary cadence in UTC cron format. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.canary_cron_expression == ""
    error_message = "canary_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "rule_watcher_cron_expression" {
  description = "Rule collector cadence in UTC cron format. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.rule_watcher_cron_expression == ""
    error_message = "rule_watcher_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "provider_schema_cron_expression" {
  description = "Global provider-schema refresh cadence in UTC cron format. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.provider_schema_cron_expression == ""
    error_message = "provider_schema_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "log_retention_days" {
  description = "Log Analytics retention in days. UI-configurable post-deploy; 30 is the day-zero default."
  type        = number
  default     = 30
}

variable "additional_tags" {
  description = "Fork-supplied tags merged on top of the base FDAI tag set. Use the `fdai:` namespace for FDAI-owned keys (e.g. fdai:cost-center, fdai:owner, fdai:criticality); customer values live here, never in the base_tags literal."
  type        = map(string)
  default     = {}
}

variable "cost_vertical" {
  description = "AIOps vertical this deployment's cost is attributed to (rendered as the `fdai:vertical` tag). 'shared' for cross-vertical control-plane infra."
  type        = string
  default     = "shared"

  validation {
    condition     = contains(["shared", "resilience", "change-safety", "cost-governance"], var.cost_vertical)
    error_message = "cost_vertical must be one of: shared, resilience, change-safety, cost-governance."
  }
}

# -----------------------------------------------------------------------
# Seam-kind selectors (approved alternates per csp-neutrality.md)
# -----------------------------------------------------------------------

variable "compute_kind" {
  description = "Runtime seam implementation selected for a new installation."
  type        = string
  default     = "container_apps"
  validation {
    condition     = contains(["container_apps", "aks"], var.compute_kind)
    error_message = "compute_kind must be one of: 'container_apps', 'aks'."
  }
}

variable "state_store_kind" {
  description = "State-store seam selected for a new installation."
  type        = string
  default     = "postgres_flex"
  validation {
    condition = (
      contains(["postgres_flex", "postgres_aks"], var.state_store_kind) &&
      (var.compute_kind == "aks" || var.state_store_kind == "postgres_flex")
    )
    error_message = "state_store_kind must be 'postgres_flex', or 'postgres_aks' with compute_kind='aks'."
  }
}

# The selector is a fail-fast public contract until a second implementation lands.
# tflint-ignore: terraform_unused_declarations
variable "event_bus_kind" {
  description = "Event-bus seam. 'event_hubs_kafka' today; 'redpanda_aks' etc. land as sibling sub-modules."
  type        = string
  default     = "event_hubs_kafka"
  validation {
    condition     = contains(["event_hubs_kafka"], var.event_bus_kind)
    error_message = "event_bus_kind must be one of: 'event_hubs_kafka'."
  }
}

variable "resource_name_suffix" {
  description = "Optional stable lowercase suffix for globally scoped Azure names. Fresh contributor deployments derive it from the target subscription; existing deployments leave it empty to preserve resource names."
  type        = string
  default     = ""

  validation {
    condition     = var.resource_name_suffix == "" || can(regex("^[a-z0-9]{6}$", var.resource_name_suffix))
    error_message = "resource_name_suffix must be empty or exactly six lowercase letters or digits."
  }
}

variable "enable_llm" {
  description = "Opt-in switch for the Azure OpenAI module (docs/roadmap/deployment/dev-and-deploy-parity.md § W-D). When false, no Cognitive Services account is created; the runtime binds the deterministic fake."
  type        = bool
  default     = false
}

variable "llm_public_network_access_enabled" {
  description = "Explicitly enable the Azure OpenAI public endpoint. The default remains private; when enabled, use tenant policy or an independently managed deny-by-default ACL to restrict trusted source addresses."
  type        = bool
  default     = false
}

variable "t1_similarity_threshold" {
  description = "Cosine-similarity floor for T1 learned-action reuse."
  type        = number
  default     = 0.8
  validation {
    condition     = var.t1_similarity_threshold >= 0 && var.t1_similarity_threshold <= 1
    error_message = "t1_similarity_threshold must be between 0 and 1."
  }
}

variable "t1_min_success_rate" {
  description = "Historical-success floor for T1 learned-action reuse."
  type        = number
  default     = 0.9
  validation {
    condition     = var.t1_min_success_rate >= 0 && var.t1_min_success_rate <= 1
    error_message = "t1_min_success_rate must be between 0 and 1."
  }
}

variable "quality_gate_confidence_threshold" {
  description = "Aggregate deterministic confidence floor for the T2 quality gate."
  type        = number
  default     = 0.7
  validation {
    condition     = var.quality_gate_confidence_threshold >= 0 && var.quality_gate_confidence_threshold <= 1
    error_message = "quality_gate_confidence_threshold must be between 0 and 1."
  }
}

variable "quality_gate_quorum" {
  description = "Minimum number of agreeing independent cross-check models."
  type        = number
  default     = 2
  validation {
    condition     = var.quality_gate_quorum >= 2 && floor(var.quality_gate_quorum) == var.quality_gate_quorum
    error_message = "quality_gate_quorum must be an integer greater than or equal to 2."
  }
}

variable "startup_kafka_settle_seconds" {
  description = "Seconds allowed for the startup probe consumer to join the operational Event Hubs group before publishing."
  type        = number
  default     = 12
  validation {
    condition     = var.startup_kafka_settle_seconds >= 0
    error_message = "startup_kafka_settle_seconds must be non-negative."
  }
}

variable "startup_probe_timeout_seconds" {
  description = "Per-probe startup readiness deadline in seconds."
  type        = number
  default     = 30
  validation {
    condition     = var.startup_probe_timeout_seconds > var.startup_kafka_settle_seconds
    error_message = "startup_probe_timeout_seconds must exceed startup_kafka_settle_seconds."
  }
}

variable "startup_phase_timeout_seconds" {
  description = "Per-phase startup readiness deadline in seconds."
  type        = number
  default     = 60
  validation {
    condition     = var.startup_phase_timeout_seconds >= var.startup_probe_timeout_seconds
    error_message = "startup_phase_timeout_seconds must be at least startup_probe_timeout_seconds."
  }
}

variable "resolved_capabilities" {
  description = "Resolved LLM capabilities produced by the bootstrap resolver (fdai.rule_catalog.schema.llm_resolver_cli). Entries with status='hil-only' MUST be filtered out before being passed here."
  type = list(object({
    name           = string
    publisher      = optional(string, "OpenAI")
    family         = string
    version        = string
    sku            = string
    capacity_tpm   = optional(number, 0)
    capacity_unit  = optional(string, "tpm")
    capacity_value = optional(number, 0)
  }))
  default = []

  validation {
    condition = alltrue([
      for capability in var.resolved_capabilities :
      contains(["tpm", "ptu"], capability.capacity_unit) &&
      (
        capability.capacity_unit == "tpm"
        ? capability.capacity_tpm >= 1000 && capability.capacity_value == 0
        : capability.capacity_tpm == 0 && capability.capacity_value >= 1
      )
    ])
    error_message = "resolved capabilities MUST use capacity_tpm for tpm or capacity_value for ptu, never both."
  }

  validation {
    condition = alltrue([
      for capability in var.resolved_capabilities :
      contains(["OpenAI", "Anthropic", "Cohere", "MistralAI"], capability.publisher)
    ])
    error_message = "resolved capabilities MUST use an allowlisted publisher."
  }

  validation {
    condition = alltrue([
      for capability in var.resolved_capabilities :
      length(trimspace(capability.version)) > 0
    ])
    error_message = "resolved capabilities MUST pin a non-empty model version."
  }
}

variable "enable_model_apim_gateway" {
  description = "Attach an FDAI model API to an existing APIM service. False keeps the minimum-cost inventory unchanged."
  type        = bool
  default     = false
}

variable "model_apim_gateway" {
  description = "Existing APIM and same-family PTU/Standard backend configuration. Required only when enable_model_apim_gateway is true."
  type = object({
    resource_group_name = string
    api_management_name = string
    gateway_url         = string
    api_name            = string
    api_path            = string
    frontend_tenant_id  = string
    frontend_audience   = string
    api_version         = optional(string, "2024-10-21")
    apim_principal_id   = string
    ptu_backend = object({
      name        = string
      url         = string
      resource_id = string
    })
    standard_backend = object({
      name        = string
      url         = string
      resource_id = string
    })
  })
  default  = null
  nullable = true

  validation {
    condition     = !var.enable_model_apim_gateway || var.model_apim_gateway != null
    error_message = "enable_model_apim_gateway requires model_apim_gateway configuration."
  }
}

variable "python_task_author_capability" {
  description = "Name of a resolved Azure OpenAI capability used to generate editable PythonTask drafts. Empty disables model authoring."
  type        = string
  default     = ""
}

variable "vm_task_enabled" {
  description = "Bind the governed Azure VM task ToolExecutor in the headless core. Does not enable live execution."
  type        = bool
  default     = false
}

variable "vm_task_enforce" {
  description = "Permit promoted tool.run-python-on-vm actions to reach Managed Run Command after risk gate and Owner HIL."
  type        = bool
  default     = false
}

variable "vm_task_run_as_user" {
  description = "Non-root guest account prepared by modules/vm-task-host."
  type        = string
  default     = "fdai-task"
}

variable "vm_task_root" {
  description = "Private guest directory for content-addressed task and run files."
  type        = string
  default     = "/var/lib/fdai/tasks"
}

variable "scheduler_tick_cron_expression" {
  description = "Container Apps Job cadence that evaluates persistent schedules. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.scheduler_tick_cron_expression == ""
    error_message = "scheduler_tick_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "automation_blueprint_cron_expression" {
  description = "Container Apps Job cadence for the automation blueprint tick. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.automation_blueprint_cron_expression == ""
    error_message = "automation_blueprint_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "baseline_measurement_enabled" {
  description = "Create the automated baseline regression measurement Job."
  type        = bool
  default     = false

  validation {
    condition     = !var.baseline_measurement_enabled
    error_message = "baseline_measurement_enabled must stay false: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "pattern_growth_measurement_enabled" {
  description = "Create the T1 pattern-growth intake measurement Job."
  type        = bool
  default     = false

  validation {
    condition     = !var.pattern_growth_measurement_enabled || var.enable_llm
    error_message = "pattern_growth_measurement_enabled requires enable_llm so the configured embedding endpoint is available."
  }

  validation {
    condition     = !var.pattern_growth_measurement_enabled
    error_message = "pattern_growth_measurement_enabled must stay false: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "measurement_scenario_set_version" {
  description = "Frozen P0 scenario-set version the automated baseline runner replays (e.g. 'v2026.07'). Bump this in lockstep with tests/scenarios/<version>/ contents so a promotion never compares metrics across versions."
  type        = string
  default     = "v2026.07"
}

variable "operational_promotion_measurement_enabled" {
  description = "Create the digest-only operational-promotion measurement Job. Disabled upstream until reviewed evidence is packaged or mounted."
  type        = bool
  default     = false

  validation {
    condition     = !var.operational_promotion_measurement_enabled
    error_message = "operational_promotion_measurement_enabled must stay false: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "operational_promotion_measurement_revision" {
  description = "Full immutable FDAI source revision expected by operational-promotion evidence."
  type        = string
  default     = ""
}

variable "operational_promotion_evidence_root" {
  description = "Absolute path inside the runtime image or protected mount containing reviewed operational-promotion evidence."
  type        = string
  default     = ""
}

variable "operational_promotion_manifest" {
  description = "Manifest path relative to operational_promotion_evidence_root."
  type        = string
  default     = ""
}


variable "dr_drill_enabled" {
  description = "Toggle the scheduled DB-DR drill Container Apps Job. Upstream ships false so a generic deploy does not incur drill cost until the fork signs off on the runbook in docs/runbooks/db-dr-drill.md."
  type        = bool
  default     = false

  validation {
    condition     = !var.dr_drill_enabled
    error_message = "dr_drill_enabled must stay false: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "dr_drill_source_server_arm_id" {
  description = "ARM id of the production Postgres Flexible Server whose PITR checkpoint the drill restores. Required when dr_drill_enabled = true."
  type        = string
  default     = ""

  validation {
    condition = (
      !var.dr_drill_enabled ||
      can(regex(
        "^/subscriptions/[0-9a-fA-F-]{36}/resourceGroups/[A-Za-z0-9._()-]{1,90}/providers/Microsoft\\.DBforPostgreSQL/flexibleServers/[A-Za-z0-9-]{3,63}$",
        var.dr_drill_source_server_arm_id,
      ))
    )
    error_message = "dr_drill_source_server_arm_id must identify one PostgreSQL Flexible Server when the drill is enabled."
  }
}

variable "dr_drill_integrity_tables" {
  description = "Ordered stable PostgreSQL tables whose row counts and deterministic checksums the DB-DR drill compares."
  type        = list(string)
  default     = ["alembic_version"]

  validation {
    condition = (
      length(var.dr_drill_integrity_tables) >= 1 &&
      length(var.dr_drill_integrity_tables) <= 16 &&
      length(var.dr_drill_integrity_tables) == length(distinct(var.dr_drill_integrity_tables)) &&
      alltrue([
        for table in var.dr_drill_integrity_tables :
        can(regex("^[a-z_][a-z0-9_]{0,62}(?:\\.[a-z_][a-z0-9_]{0,62})?$", table))
      ])
    )
    error_message = "dr_drill_integrity_tables must contain 1-16 unique lowercase PostgreSQL table identifiers."
  }
}

variable "dr_drill_dry_run" {
  description = "When true, the drill CLI validates complete non-secret configuration and exits without touching Azure. Upstream defaults to true."
  type        = bool
  default     = true
}


# ---------------------------------------------------------------------------
# Metric analyzer tick - drives the reference threshold analyzers
# out-of-band so metric-based scenarios (node_cpu_percent, http_429_rate,
# ...) get near-real-time detection. Latency envelope is bounded below by
# the metric backend: AKS Managed Prometheus scrapes on ~15 s; Azure
# Monitor Logs KQL has a 2-5 min ingestion floor. A 60 s cron is the
# safe default when enabled - it never runs faster than either backend
# can serve. See docs/roadmap/rules-and-detection/observability-and-detection.md.
# ---------------------------------------------------------------------------

variable "analyzer_tick_cron_expression" {
  description = "Cron for the analyzer and detection-readiness tick Container Apps Job. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.analyzer_tick_cron_expression == ""
    error_message = "analyzer_tick_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "slo_burn_cron_expression" {
  description = "Container Apps Job cadence for workload SLO burn evaluation. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.slo_burn_cron_expression == ""
    error_message = "slo_burn_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "slo_catalog_dir" {
  description = "Absolute path inside the Core image containing deployment-owned workload SLO YAML definitions."
  type        = string
  default     = "/app/rule-catalog/slo"
}

variable "forecast_tick_cron_expression" {
  description = "Cron for the forecast evaluation tick Job. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.forecast_tick_cron_expression == ""
    error_message = "forecast_tick_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "cost_governance_image" {
  description = "Optional digest-pinned fdai-cost-governance image reference. Empty keeps package jobs absent."
  type        = string
  default     = ""

  validation {
    condition = var.cost_governance_image == "" || can(regex(
      "^[a-z0-9.-]+(?::[0-9]+)?/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$",
      var.cost_governance_image
    ))
    error_message = "cost_governance_image must be empty or a digest-pinned lowercase image reference."
  }
}

variable "cost_governance_collector_cron_expression" {
  description = "UTC cron for the optional activation-gated cost collector."
  type        = string
  default     = ""
}

variable "cost_governance_analyzer_cron_expression" {
  description = "UTC cron for the optional activation-gated cost analyzer."
  type        = string
  default     = ""
}

variable "cost_governance_scope_id" {
  description = "Deployment-owned Azure Cost Management scope. Empty while package jobs are absent."
  type        = string
  default     = ""
}

variable "cost_governance_known_service_ids_json" {
  description = "Deployment-owned JSON list of ontology-grounded service ids."
  type        = string
  default     = ""
}

variable "cost_governance_ontology_release_id" {
  description = "Exact ontology release id bound to optional cost jobs."
  type        = string
  default     = ""
}

variable "cost_governance_ontology_release_digest" {
  description = "Exact SHA-256 ontology release digest bound to optional cost jobs."
  type        = string
  default     = ""
}

variable "forecast_targets_json" {
  description = "JSON array of governed forecast target specifications."
  type        = string
  default     = ""
  sensitive   = false
}

# ---------------------------------------------------------------------------
# Azure inventory reconciliation. Runs on the VNet-integrated Container Apps
# environment under a dedicated read-only managed identity.
# ---------------------------------------------------------------------------

variable "inventory_cron_expression" {
  description = "Cron for the one-shot inventory sync. Every run is a full Resource Graph scan with no due check. Empty disables the job."
  type        = string
  default     = "*/5 * * * *"
}

variable "inventory_kubernetes_api_server" {
  description = "Credential-free HTTPS AKS API endpoint for optional runtime topology inventory."
  type        = string
  default     = ""

  validation {
    condition = (
      var.inventory_kubernetes_api_server == "" ||
      startswith(var.inventory_kubernetes_api_server, "https://")
    )
    error_message = "inventory_kubernetes_api_server must be empty or use HTTPS."
  }
}

variable "inventory_kubernetes_cluster_ref" {
  description = "Exact AKS cluster ARM id bound to runtime topology inventory."
  type        = string
  default     = ""

  validation {
    condition = (
      var.inventory_kubernetes_cluster_ref == "" ||
      can(regex(
        "^/subscriptions/[^/]+/resourcegroups/[^/]+/providers/microsoft\\.containerservice/managedclusters/[^/]+$",
        lower(var.inventory_kubernetes_cluster_ref),
      ))
    )
    error_message = "inventory_kubernetes_cluster_ref must be empty or an exact AKS managed-cluster ARM resource id."
  }
}

variable "inventory_kubernetes_ca_pem" {
  description = "Public CA PEM used to verify the configured AKS API endpoint."
  type        = string
  default     = ""
}

variable "inventory_kubernetes_audience" {
  description = "Deployment-supplied audience for the short-lived AKS workload identity token."
  type        = string
  default     = ""
}

variable "inventory_kubernetes_subscription_discovery_enabled" {
  description = "Discover current and future AKS clusters across the selected subscription for read-only inventory. Explicit static bindings take precedence."
  type        = bool
  default     = true
}

variable "enable_inventory_monitoring_reader" {
  description = "Grant the inventory identity Monitoring Reader for explicitly selected telemetry observation."
  type        = bool
  default     = false
}

variable "enable_inventory_log_analytics_reader" {
  description = "Grant the inventory identity Log Analytics Reader on the FDAI workspace."
  type        = bool
  default     = false
}

variable "enable_inventory_cost_management_reader" {
  description = "Grant the inventory identity Cost Management Reader for the selected scope."
  type        = bool
  default     = false
}

variable "enable_inventory_aks_reader" {
  description = "Grant the inventory identity the AKS read-only roles selected by the product profile."
  type        = bool
  default     = false
}

variable "enable_inventory_evidence_store_reader" {
  description = "Enable the observation profile's read-only evidence-store role."
  type        = bool
  default     = false
}

variable "inventory_kubernetes_cluster_bindings_json" {
  description = "Sensitive deployment JSON for at most 32 exact AKS workload-identity observation bindings. Mutually exclusive with legacy single-cluster values."
  type        = string
  sensitive   = true
  default     = ""

  validation {
    condition = (
      var.inventory_kubernetes_cluster_bindings_json == "" ||
      can([
        for binding in jsondecode(var.inventory_kubernetes_cluster_bindings_json) : {
          cluster_ref = binding.cluster_ref
          api_server  = binding.api_server
          auth_mode   = binding.auth_mode
          ca_pem      = binding.ca_pem
          audience    = binding.audience
        }
      ])
    )
    error_message = "inventory_kubernetes_cluster_bindings_json must be empty or a JSON array of workload-identity AKS bindings."
  }

  validation {
    condition = (
      var.inventory_kubernetes_cluster_bindings_json == "" ||
      can(
        length(jsondecode(var.inventory_kubernetes_cluster_bindings_json)) >= 1 &&
        length(jsondecode(var.inventory_kubernetes_cluster_bindings_json)) <= 32 &&
        alltrue([
          for binding in jsondecode(var.inventory_kubernetes_cluster_bindings_json) :
          can(regex(
            "^/subscriptions/[^/]+/resourcegroups/[^/]+/providers/microsoft\\.containerservice/managedclusters/[^/]+$",
            lower(binding.cluster_ref),
          )) &&
          startswith(binding.api_server, "https://") &&
          binding.auth_mode == "workload-identity" &&
          binding.ca_pem != "" &&
          binding.audience != ""
        ])
      )
    )
    error_message = "AKS fleet bindings require 1-32 exact ARM ids, HTTPS endpoints, workload identity, CA PEM, and audience."
  }
}

variable "browser_evidence_cleanup_cron_expression" {
  description = "Cron for the bounded browser-evidence retention Job. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.browser_evidence_cleanup_cron_expression == ""
    error_message = "browser_evidence_cleanup_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "browser_evidence_cleanup_limit" {
  description = "Maximum expired browser-evidence artifacts removed by one scheduled run."
  type        = number
  default     = 100

  validation {
    condition     = var.browser_evidence_cleanup_limit >= 1 && var.browser_evidence_cleanup_limit <= 500 && floor(var.browser_evidence_cleanup_limit) == var.browser_evidence_cleanup_limit
    error_message = "browser_evidence_cleanup_limit must be an integer in [1, 500]."
  }
}

variable "operational_history_lifecycle_cron_expression" {
  description = "UTC cron for the shadow operational-history lifecycle Job. The archive storage follows enable_operational_history and is kept. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.operational_history_lifecycle_cron_expression == ""
    error_message = "operational_history_lifecycle_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "operational_history_lifecycle_max_partitions" {
  description = "Maximum operational-history partitions examined by one bounded Job pass."
  type        = number
  default     = 32

  validation {
    condition     = var.operational_history_lifecycle_max_partitions >= 1 && var.operational_history_lifecycle_max_partitions <= 256 && floor(var.operational_history_lifecycle_max_partitions) == var.operational_history_lifecycle_max_partitions
    error_message = "operational_history_lifecycle_max_partitions must be an integer in [1, 256]."
  }
}

variable "observation_campaign_cron_expression" {
  description = "Cron for the separate observation campaign Job. The Core service runs its own observation loop. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.observation_campaign_cron_expression == ""
    error_message = "observation_campaign_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "wara_assessment_cron_expression" {
  description = "Cron for the read-only WARA assessment. No runner is available, so only an empty value is accepted."
  type        = string
  default     = ""

  validation {
    condition     = var.wara_assessment_cron_expression == ""
    error_message = "wara_assessment_cron_expression must stay empty: its Python runner was removed and no FDAI image contains a replacement, so the job could not start."
  }
}

variable "wara_assessment_workload_ids" {
  description = "Deployment-owned ontology Workload ids assessed by the scheduled WARA job."
  type        = list(string)
  default     = []

  validation {
    condition = (
      length(var.wara_assessment_workload_ids) <= 1
      && length(var.wara_assessment_workload_ids) == length(distinct(var.wara_assessment_workload_ids))
      && alltrue([
        for value in var.wara_assessment_workload_ids :
        value == trimspace(value) && value != ""
      ])
    )
    error_message = "wara_assessment_workload_ids must contain at most one non-empty value."
  }
}

variable "wara_assessment_workload_tags" {
  description = "Reviewed WARA workload-class tags keyed by configured Workload id."
  type        = map(list(string))
  default     = {}

  validation {
    condition = (
      length(var.wara_assessment_workload_tags) <= 1 &&
      alltrue([
        for workload_id, tags in var.wara_assessment_workload_tags :
        workload_id == trimspace(workload_id) &&
        workload_id != "" &&
        length(tags) <= 16 &&
        tags == sort(distinct(tags)) &&
        alltrue([for value in tags : value == trimspace(value) && value != ""])
      ])
    )
    error_message = "wara_assessment_workload_tags must contain at most one workload key with at most 16 ordered unique non-empty tags."
  }
}

variable "wara_assessment_inventory_freshness_seconds" {
  description = "Maximum promoted inventory age admitted by the WARA job."
  type        = number
  default     = 86400

  validation {
    condition = (
      var.wara_assessment_inventory_freshness_seconds >= 1
      && var.wara_assessment_inventory_freshness_seconds <= 604800
      && floor(var.wara_assessment_inventory_freshness_seconds) == var.wara_assessment_inventory_freshness_seconds
    )
    error_message = "wara_assessment_inventory_freshness_seconds must be an integer in [1, 604800]."
  }
}

variable "wara_assessment_run_slot_seconds" {
  description = "Idempotency-correlation slot matching the WARA schedule cadence."
  type        = number
  default     = 86400

  validation {
    condition     = contains([3600, 86400], var.wara_assessment_run_slot_seconds)
    error_message = "wara_assessment_run_slot_seconds must be 3600 or 86400."
  }
}

variable "enable_realtime_inventory_discovery" {
  description = "Enable managed-identity Event Grid delivery of subscription resource writes and deletes to Huginn's raw inventory topic."
  type        = bool
  default     = true
}

variable "inventory_sources" {
  description = "Ordered inventory source fallback list. Supported values: arg,arm."
  type        = string
  default     = "arg,arm"
}

variable "inventory_freshness_seconds" {
  description = "Maximum active inventory age before graph-dependent decisions degrade to HIL."
  type        = number
  default     = 86400

  validation {
    condition     = var.inventory_freshness_seconds >= 1
    error_message = "inventory_freshness_seconds must be >= 1."
  }
}

variable "inventory_reconciliation_interval_seconds" {
  description = "Minimum age of the last successful inventory snapshot before a routine full reconciliation."
  type        = number
  default     = 21600

  validation {
    condition     = var.inventory_reconciliation_interval_seconds >= 60
    error_message = "inventory_reconciliation_interval_seconds must be >= 60."
  }
}

variable "inventory_change_min_interval_seconds" {
  description = "Floor between change-triggered reconciliations."
  type        = number
  default     = 120

  validation {
    condition     = var.inventory_change_min_interval_seconds >= 1 && var.inventory_change_min_interval_seconds <= var.inventory_reconciliation_interval_seconds
    error_message = "inventory_change_min_interval_seconds must be in [1, inventory_reconciliation_interval_seconds]."
  }
}

variable "inventory_progress_deadline_seconds" {
  description = "Re-arming no-progress deadline for one inventory source attempt."
  type        = number
  default     = 900

  validation {
    condition     = var.inventory_progress_deadline_seconds >= 60
    error_message = "inventory_progress_deadline_seconds must be >= 60."
  }
}

variable "inventory_attempt_deadline_seconds" {
  description = "Absolute wall-clock ceiling for one inventory source attempt."
  type        = number
  default     = 1500

  validation {
    condition     = var.inventory_attempt_deadline_seconds >= var.inventory_progress_deadline_seconds && var.inventory_attempt_deadline_seconds <= 1740
    error_message = "inventory_attempt_deadline_seconds must be in [inventory_progress_deadline_seconds, 1740]."
  }
}

variable "inventory_arg_requests_per_second" {
  description = "Sustained Azure Resource Graph request budget shared by every shard of one scan."
  type        = number
  default     = 3

  validation {
    condition     = var.inventory_arg_requests_per_second > 0 && var.inventory_arg_requests_per_second <= 100
    error_message = "inventory_arg_requests_per_second must be in (0, 100]."
  }
}

variable "analyzer_targets_json" {
  description = "Optional JSON array of {resource_id, kind} pairs the analyzer tick investigates each fire. Empty uses the durable inventory projection; the CLI exits quietly only when both sources are empty. Kind MUST match one of KIND_AKS / KIND_MYSQL / KIND_AZURE_OPENAI / KIND_APP_GATEWAY / KIND_API_MANAGEMENT (see src/fdai/core/investigation/analyzers.py)."
  type        = string
  default     = ""
}

variable "trace_topologies_json" {
  description = "Optional JSON array of {topology_ref, resource_ref, expected_hops} declarations evaluated by the analyzer Job. Empty disables distributed-trace continuity checks."
  type        = string
  default     = ""
}

variable "analyzer_window_seconds" {
  description = "Optional window (seconds) each analyzer looks back on this tick. Empty -> CLI default (300 s)."
  type        = string
  default     = ""
}

variable "trace_window_seconds" {
  description = "Optional trace-continuity detection window (seconds). One window yields at most one finding, so this MUST be several times shorter than the correlation window. Empty -> analyzer window."
  type        = string
  default     = "60"
}

variable "analyzer_budget_seconds" {
  description = "Optional budget (seconds) the coordinator applies to the whole tick before it marks BUDGET_EXCEEDED. Empty -> CLI default (60 s)."
  type        = string
  default     = ""
}

variable "prometheus_endpoint" {
  description = "Base URL of a Prometheus-compatible query API (AKS Managed Prometheus data-collection endpoint, self-hosted Prom, Thanos, Cortex, Mimir). When non-empty, wire_azure_container binds PrometheusMetricProvider as the primary route for its supported metrics with Azure Monitor Logs as the fallback for non-AKS metrics (RoutedMetricProvider composite). Empty (default) keeps AML-only (or Noop) binding."
  type        = string
  default     = ""
}

variable "prometheus_audience" {
  description = "OIDC audience for the Prometheus bearer token. AKS Managed Prometheus with AAD requires 'https://prometheus.monitor.azure.com'. Empty -> unauthenticated Prom (self-hosted / behind network policy)."
  type        = string
  default     = ""
}


# ---------------------------------------------------------------------------
# Private networking (policy-locked tenants).
# ---------------------------------------------------------------------------
variable "enable_private_networking" {
  description = "When true, provision a VNet + a Key Vault private endpoint + private DNS and bind the Container App Environment to a delegated subnet, and lock the Key Vault to private access. Required on any tenant that enforces 'Key Vault public network access disabled'. When false (day-zero default) the deploy stays fully public. See docs/roadmap/deployment/deploy-and-onboard.md (private-networking layer). NOTE: with this enabled, `terraform apply` MUST run from a host with VNet line-of-sight to the KV private endpoint (a CI runner or jumpbox inside the VNet); the operator laptop cannot write secrets to a private-only vault."
  type        = bool
  default     = false
}

variable "enable_aks_key_vault_private_access" {
  description = "Recover an AKS baseline when authoritative readback finds the existing Key Vault forced public-disabled. Creates only the Key Vault private endpoint, private DNS links, and required runner/app VNet peering; it does not enable the full private-networking profile."
  type        = bool
  default     = false
}

variable "enable_aks_document_storage_private_access" {
  description = "Recover an AKS baseline when authoritative readback finds the existing document storage account forced public-disabled. Creates only its Blob/DFS private endpoints, private DNS links, and required runner/app VNet peering."
  type        = bool
  default     = false
}

variable "enable_private_postgres" {
  description = "When true, place PostgreSQL Flexible Server on the delegated VNet subnet, use private DNS, disable public access, and remove the AllowAllAzureServices firewall rule. Requires enable_private_networking. Existing environments opt in explicitly because changing this setting replaces the server."
  type        = bool
  default     = false
}

# ---------------------------------------------------------------------------
# Ops/hub VNet peering (private-networking deploys via the bootstrap runner).
# Supplied from `infra/bootstrap` outputs (ops_vnet_id / ops_vnet_name /
# ops_resource_group_name). When set with enable_private_networking, the app
# spoke VNet peers to the ops hub both ways and links its private DNS zones to
# the ops VNet so the runner resolves the app's private endpoints.
# ---------------------------------------------------------------------------
variable "runner_vnet_id" {
  description = "Ops/hub VNet resource id (from infra/bootstrap output ops_vnet_id). Empty disables peering + DNS linking."
  type        = string
  default     = ""
}

variable "runner_vnet_name" {
  description = "Ops/hub VNet name (from infra/bootstrap output ops_vnet_name). Needed to create the hub->spoke peering on the ops VNet."
  type        = string
  default     = ""
}

variable "ops_resource_group_name" {
  description = "Ops/hub resource group name (from infra/bootstrap output ops_resource_group_name). Holds the ops VNet the hub->spoke peering attaches to."
  type        = string
  default     = ""
}

variable "operator_access_vnets" {
  description = "Existing same-subscription operator-host VNets that require direct workload peering and private DNS resolution. Deployment-specific values stay outside source control."
  type = map(object({
    id                  = string
    name                = string
    resource_group_name = string
  }))
  default = {}

  validation {
    condition = alltrue([
      for key, vnet in var.operator_access_vnets :
      can(regex("^[a-z0-9-]{1,32}$", key)) &&
      startswith(lower(vnet.id), "/subscriptions/") &&
      trimspace(vnet.name) != "" &&
      trimspace(vnet.resource_group_name) != ""
    ])
    error_message = "operator_access_vnets keys must be lowercase tokens and each VNet must provide a full Azure resource ID, name, and resource group."
  }
}

variable "operator_private_dns_zones" {
  description = "Existing workload Private DNS zones linked to each operator-access VNet. Select one authoritative zone per DNS namespace."
  type = map(object({
    name                = string
    resource_group_name = string
  }))
  default = {}

  validation {
    condition = alltrue([
      for key, zone in var.operator_private_dns_zones :
      can(regex("^[a-z0-9-]{1,20}$", key)) &&
      trimspace(zone.name) != "" &&
      trimspace(zone.resource_group_name) != ""
    ])
    error_message = "operator_private_dns_zones keys must be lowercase tokens and each zone must provide a name and resource group."
  }
}

variable "operator_inventory_principal_ids" {
  description = "Managed Identity principal IDs that receive subscription Reader for read-only Azure inventory from operator hosts."
  type        = map(string)
  default     = {}

  validation {
    condition = alltrue([
      for key, principal_id in var.operator_inventory_principal_ids :
      can(regex("^[a-z0-9-]{1,20}$", key)) &&
      can(regex("^[0-9a-fA-F-]{36}$", principal_id))
    ])
    error_message = "operator_inventory_principal_ids keys must be lowercase tokens and values must be Managed Identity principal GUIDs."
  }
}

# ---------------------------------------------------------------------------
# Monitoring (opt-in). When enabled, provision an action group + metric alerts
# + diagnostic settings for the control-plane resources. Alerts are a human
# signal only - they never take an autonomous action.
# ---------------------------------------------------------------------------
variable "enable_monitoring" {
  description = "Provision the monitoring module (action group + metric alerts + diagnostic settings). Default false so a day-zero deploy stays alert-free until an alert destination is configured."
  type        = bool
  default     = false
}

variable "alert_email" {
  description = "Email that receives Azure Monitor alerts (used when enable_monitoring = true). Empty = no email receiver."
  type        = string
  default     = ""
}

variable "alert_webhook_url" {
  description = "Webhook (Teams/Slack/PagerDuty ingest) for Azure Monitor alerts. Empty = none. Never commit a populated value; supply via tfvars/CI secret."
  type        = string
  default     = ""
  sensitive   = true
}

variable "enable_alert_noise_pilot" {
  description = "Create one dev-only Core Container App replica alert and dedicated test Action Group for exact alert-noise qualification."
  type        = bool
  default     = false
}

variable "alert_noise_pilot_phase" {
  description = "Exact alert-noise pilot threshold phase. Baseline is inert; treatment changes only the threshold."
  type        = string
  default     = "baseline"

  validation {
    condition     = contains(["baseline", "treatment"], var.alert_noise_pilot_phase)
    error_message = "alert_noise_pilot_phase must be baseline or treatment."
  }
}

variable "alert_noise_pilot_email" {
  description = "Dedicated approved dev test recipient. Never commit a populated value."
  type        = string
  default     = ""
  sensitive   = true
}

variable "enable_chatops_hil" {
  description = "Enable signed ChatOps delivery for runtime HIL approvals."
  type        = bool
  default     = false
}

variable "chatops_webhook_url" {
  description = "Teams-compatible HIL webhook URL. Supply through CI secret; never commit a value."
  type        = string
  default     = ""
  sensitive   = true
}

variable "chatops_webhook_secret" {
  description = "HMAC secret shared by HIL card delivery and the decision callback."
  type        = string
  default     = ""
  sensitive   = true
}

variable "notification_receipt_secret" {
  description = "HMAC secret a publishing automation signs notification delivery receipts with. Empty disables the receipt ingress."
  type        = string
  default     = ""
  sensitive   = true
}

variable "enable_teams_notification_delivery" {
  description = "Explicitly activate A2/A4 Teams Workflows delivery in the control plane. Saving or testing an endpoint never activates it."
  type        = bool
  default     = false
}

variable "enable_stewardship_governance" {
  description = "Enable automatic handover draft PR creation and signed GitHub merge audit on the ingestion gateway."
  type        = bool
  default     = false
}

variable "enable_catalog_review" {
  description = "Enable the standalone frozen-scenario draft-only catalog review checkpoint."
  type        = bool
  default     = false
}

variable "catalog_review_default_branch" {
  description = "Protected base branch for standalone catalog review drafts."
  type        = string
  default     = "main"

  validation {
    condition     = can(regex("^[A-Za-z0-9][A-Za-z0-9._/-]{0,254}$", var.catalog_review_default_branch))
    error_message = "catalog_review_default_branch must be one bounded Git branch name."
  }
}

variable "gitops_owner" {
  description = "GitHub owner for stewardship governance draft PRs."
  type        = string
  default     = ""
}

variable "gitops_repo" {
  description = "GitHub repository for stewardship governance draft PRs."
  type        = string
  default     = ""
}

variable "gitops_token" {
  description = "Compatibility GitHub installation token for governance PR delivery. Mutually exclusive with GitHub App credentials."
  type        = string
  default     = ""
  sensitive   = true
}

variable "github_app_client_id" {
  description = "GitHub App client id used to mint refreshable installation tokens."
  type        = string
  default     = ""
}

variable "github_app_installation_id" {
  description = "GitHub App installation id scoped to the governed configuration repository."
  type        = string
  default     = ""

  validation {
    condition     = var.github_app_installation_id == "" || can(regex("^[1-9][0-9]*$", var.github_app_installation_id))
    error_message = "github_app_installation_id must be a positive integer string."
  }
}

variable "github_app_private_key" {
  description = "GitHub App RSA private key. Supply through CI secret; never commit a value."
  type        = string
  default     = ""
  sensitive   = true
}

variable "github_webhook_secret" {
  description = "HMAC secret for the GitHub stewardship merge webhook."
  type        = string
  default     = ""
  sensitive   = true
}

variable "enable_email_notifications" {
  description = "Provision Azure Communication Services Email and bind the send-only A2/A4 notification channels."
  type        = bool
  default     = false
}

variable "notification_email_recipients" {
  description = "Email recipients for A2 operational alerts and A4 digests. Supply through CI variables; never commit populated addresses."
  type        = list(string)
  default     = []

  validation {
    condition = (
      !var.enable_email_notifications ||
      (length(var.notification_email_recipients) > 0 && alltrue([
        for address in var.notification_email_recipients : can(regex("^[^@[:space:]]+@[^@[:space:]]+[.][^@[:space:]]+$", address))
      ]))
    )
    error_message = "enable_email_notifications requires at least one syntactically valid notification_email_recipients entry."
  }
}

variable "email_data_location" {
  description = "ACS Email data-at-rest geography. This is independent from the Azure resource region."
  type        = string
  default     = "Korea"
}

variable "import_existing_email_notifications" {
  description = "Import a pre-existing ACS Email stack into Terraform state. Use only for the first convergence plan after an approved out-of-band bootstrap."
  type        = bool
  default     = false
}

# ---------------------------------------------------------------------------
# Operator console (layer 3) - Azure Static Web App hosting the read-only SPA.
# Default false so a day-zero deploy stays headless; a fork/operator opts in.
# ---------------------------------------------------------------------------
variable "enable_console" {
  description = "Provision the operator console module (Azure Static Web App hosting console/dist/). Default false so the day-zero deploy stays headless (control plane only)."
  type        = bool
  default     = false
}

variable "console_region" {
  description = "Region for the console Static Web App. Azure Static Web Apps is NOT available in every region (e.g. koreacentral is unsupported), so this is decoupled from var.region and defaults to the nearest supported region."
  type        = string
  default     = "eastasia"

  validation {
    condition     = contains(["westus2", "centralus", "eastus2", "westeurope", "eastasia"], var.console_region)
    error_message = "console_region must be an Azure Static Web Apps region: westus2, centralus, eastus2, westeurope, eastasia."
  }
}

variable "enable_design_mocks" {
  description = "Provision the isolated Azure Static Web App for the allowlisted design-review artifact."
  type        = bool
  default     = false
}

variable "design_mocks_region" {
  description = "Region for the design-mocks Static Web App. This is decoupled from var.region because Static Web Apps is not available in every region."
  type        = string
  default     = "eastasia"

  validation {
    condition     = contains(["westus2", "centralus", "eastus2", "westeurope", "eastasia"], var.design_mocks_region)
    error_message = "design_mocks_region must be an Azure Static Web Apps region: westus2, centralus, eastus2, westeurope, eastasia."
  }
}

# ---------------------------------------------------------------------------
# Operator console Operator API (layer 3 backend) - Azure Container App serving
# `fdai.delivery.operator_api.prod:app`. Default off so the day-zero deploy stays
# headless. Tenant-specific Entra/RBAC ids are supplied via CI Variables.
# ---------------------------------------------------------------------------
variable "enable_operator_api" {
  description = "Provision the console Operator API Container App + migration job. Default false so the day-zero deploy stays headless."
  type        = bool
  default     = false
}

variable "enable_runtime_call_evidence" {
  description = "Enable the deployed Inventory Job runtime-call telemetry source independently of legacy Operator API ownership."
  type        = bool
  default     = false
}

variable "enable_operator_channel_edge" {
  description = "Provision the dedicated non-executor identity used by the standalone Operator channel edge. The Container App remains in the operator-service deployment root."
  type        = bool
  default     = false
}

variable "operator_channel_edge_secret_ids" {
  description = "Additional versionless Key Vault secret resource ids readable by the channel-edge identity. The platform grants the Operator DSN separately; supply only enabled provider and principal configuration secrets."
  type        = set(string)
  default     = []
}

variable "enable_isolated_executor" {
  description = "Provision the internal SD-07 isolated Executor in shadow-only mode. Effect authority remains disabled until SD-08."
  type        = bool
  default     = false
}

variable "enable_governed_execution" {
  description = "Select governed execution surfaces and privileged executor identities. Default false for observation-first deployment."
  type        = bool
  default     = false
}

variable "product_profile_json" {
  description = "Canonical authority-neutral product profile injected into Core runtime composition."
  type        = string
  default     = "{\"add_ons\":[],\"authority_granted\":false,\"name\":\"observation-first\",\"observation_permissions\":{\"base_role\":\"Reader\",\"selected_sources\":[]},\"schema_version\":\"fdai.product-profile.v1\"}"

  validation {
    condition = (
      can(jsondecode(var.product_profile_json)) &&
      try(jsondecode(var.product_profile_json).schema_version, "") == "fdai.product-profile.v1" &&
      try(jsondecode(var.product_profile_json).name, "") == "observation-first" &&
      try(jsondecode(var.product_profile_json).authority_granted, true) == false &&
      length(setsubtract(
        toset(try(jsondecode(var.product_profile_json).add_ons, [])),
        toset([
          "enterprise-identity-governance",
          "governed-execution",
          "notifications",
          "read-only-console",
        ]),
      )) == 0 &&
      try(jsondecode(var.product_profile_json).observation_permissions.base_role, "") == "Reader" &&
      length(setsubtract(
        toset(try(jsondecode(var.product_profile_json).observation_permissions.selected_sources, [])),
        toset([
          "aks",
          "azure-monitor",
          "cost-management",
          "evidence-store",
          "log-analytics",
        ]),
      )) == 0
    )
    error_message = "product_profile_json must be the authority-neutral observation-first contract with only supported add-ons and read roles."
  }
}

variable "development_authority_profile_json" {
  description = "Not supported. No service reads this approval setting, so it must stay empty."
  type        = string
  default     = ""
  sensitive   = true

  validation {
    condition     = trimspace(var.development_authority_profile_json) == ""
    error_message = "development_authority_profile_json has no effect, because no service reads it. Every real change needs another person. Leave it empty."
  }
}

variable "development_authority_executor_principal" {
  description = "Not supported. No service reads this approval setting, so it must stay empty."
  type        = string
  default     = ""
  sensitive   = true

  validation {
    condition     = trimspace(var.development_authority_executor_principal) == ""
    error_message = "development_authority_executor_principal has no effect, because no service reads it. Every real change needs another person. Leave it empty."
  }
}

variable "enable_isolated_executor_authority_cutover" {
  description = "Move the dev operations gateway caller authority and vertical execution identities from Core to the isolated Executor. Requires both the isolated Executor and gateway."
  type        = bool
  default     = false
}

variable "operator_api_image" {
  description = "Container image for the Operator API (the fdai runtime image built with the `serve` extra, e.g. `<acr>/fdai:dev`). Empty falls back to core_image, which is only valid if that image carries uvicorn + alembic."
  type        = string
  default     = ""
}

variable "operator_api_migration_image" {
  description = "Digest-pinned image for the one-off Operator schema migration Job. Empty falls back to operator_api_image for backward compatibility."
  type        = string
  default     = ""

  validation {
    condition     = var.operator_api_migration_image == "" || can(regex("@sha256:[0-9a-f]{64}$", var.operator_api_migration_image))
    error_message = "operator_api_migration_image must be empty or an image reference pinned by sha256 digest."
  }
}

variable "operator_api_resolved_models_path" {
  description = "Container path to resolved-models.json for the Command Deck narrator. Empty disables narrator routes. Supplied via CI Variables; never committed with environment-specific values."
  type        = string
  default     = ""
}

variable "resolved_models_json" {
  description = "Exact resolver JSON sealed into the protected plan and supplied to Core and Operator runtime composition."
  type        = string
  sensitive   = true
  default     = ""

  validation {
    condition     = var.resolved_models_json == "" || can(jsondecode(var.resolved_models_json))
    error_message = "resolved_models_json must be empty or valid JSON."
  }
}

variable "resolved_models_sha256" {
  description = "SHA-256 digest of resolved_models_json sealed into the protected plan."
  type        = string
  default     = ""

  validation {
    condition     = var.resolved_models_sha256 == "" || can(regex("^[0-9a-f]{64}$", var.resolved_models_sha256))
    error_message = "resolved_models_sha256 must be empty or a lowercase SHA-256 digest."
  }
}

variable "operator_api_narrator_probe_interval_seconds" {
  description = "Periodic narrator model latency-probe interval in seconds."
  type        = number
  default     = 300

  validation {
    condition     = var.operator_api_narrator_probe_interval_seconds >= 30
    error_message = "operator_api_narrator_probe_interval_seconds MUST be >= 30."
  }
}

variable "operator_api_web_search_enabled" {
  description = "Enable controlled Azure Responses web search for eligible chat turns."
  type        = bool
  default     = false
}

variable "operator_api_web_search_allowed_domains" {
  description = "Exact public source hosts allowed for conversational web search."
  type        = list(string)
  default     = []

  validation {
    condition = (
      length(var.operator_api_web_search_allowed_domains) <= 100 &&
      alltrue([
        for domain in var.operator_api_web_search_allowed_domains :
        can(regex("^[A-Za-z0-9](?:[A-Za-z0-9.-]{0,251}[A-Za-z0-9])?$", domain))
      ])
    )
    error_message = "operator_api_web_search_allowed_domains MUST contain at most 100 host names without schemes or paths."
  }
}

variable "operator_api_web_search_max_results" {
  description = "Maximum citations retained from one conversational web search."
  type        = number
  default     = 3

  validation {
    condition     = var.operator_api_web_search_max_results >= 1 && var.operator_api_web_search_max_results <= 10
    error_message = "operator_api_web_search_max_results MUST be in [1, 10]."
  }
}

variable "operator_api_web_search_budget_ms" {
  description = "Per-search Azure Responses timeout in milliseconds."
  type        = number
  default     = 15000

  validation {
    condition     = var.operator_api_web_search_budget_ms >= 1
    error_message = "operator_api_web_search_budget_ms MUST be >= 1."
  }
}

variable "operator_api_web_search_probe_interval_seconds" {
  description = "Periodic web-search candidate model probe interval in seconds."
  type        = number
  default     = 300

  validation {
    condition     = var.operator_api_web_search_probe_interval_seconds >= 30
    error_message = "operator_api_web_search_probe_interval_seconds MUST be >= 30."
  }
}

variable "operator_api_audience" {
  description = "Expected JWT aud claim (FDAI_API_AUDIENCE): the fdai-api application client id, which v2 access tokens carry as aud. Do not use the api:// App ID URI or the OAuth scope string. Supplied via CI Variables; never committed."
  type        = string
  default     = ""
  validation {
    condition     = var.operator_api_audience == "" || can(regex("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$", var.operator_api_audience))
    error_message = "operator_api_audience must be the fdai-api application (client) ID that v2 access tokens carry as aud, not the api:// App ID URI or the scope string."
  }
}

variable "rbac_readers_group_id" {
  description = "Entra security group id mapped to Reader (FDAI_RBAC_READERS_GROUP_ID). Via CI Variables."
  type        = string
  default     = ""
}

variable "rbac_contributors_group_id" {
  description = "Entra security group id mapped to Contributor. Via CI Variables."
  type        = string
  default     = ""
}

variable "rbac_approvers_group_id" {
  description = "Entra security group id mapped to Approver. Via CI Variables."
  type        = string
  default     = ""
}

variable "rbac_owners_group_id" {
  description = "Entra security group id mapped to Owner. Via CI Variables."
  type        = string
  default     = ""
}

variable "rbac_break_glass_group_id" {
  description = "Entra security group id mapped to break-glass. Via CI Variables."
  type        = string
  default     = ""
}

variable "operator_api_cors_allow_origins" {
  description = "Comma-separated allowed origins for the console SPA (e.g. the Static Web App origin). MUST NOT contain `*` outside dev."
  type        = string
  default     = ""
}

variable "operator_api_iam_directory_provider" {
  description = "Human identity directory adapter for IAM user search. Empty disables search; set entra only after Graph User.Read.All admin consent for the Operator API managed identity."
  type        = string
  default     = ""

  validation {
    condition     = contains(["", "entra"], var.operator_api_iam_directory_provider)
    error_message = "operator_api_iam_directory_provider MUST be empty or entra."
  }
}

variable "stewardship_maintainers" {
  description = "Comma-separated FDAI maintainer Entra user object ids. Supplied through deployment configuration and exposed as FDAI_MAINTAINERS."
  type        = string
  default     = ""
}

variable "stewardship_agent_bindings" {
  description = "Agent name to comma-separated user:<oid> or group:<oid> stewardship bindings. Supplied through deployment configuration and exposed as FDAI_STEWARD_<AGENT>."
  type        = map(string)
  default     = {}

  validation {
    condition = alltrue([
      for agent, binding in var.stewardship_agent_bindings :
      contains(["Odin", "Thor", "Forseti", "Huginn", "Heimdall", "Vidar", "Var", "Bragi", "Saga", "Mimir", "Muninn", "Norns", "Njord", "Freyr", "Loki"], agent) && trimspace(binding) != ""
    ])
    error_message = "stewardship_agent_bindings keys MUST be pantheon agent names and values MUST be non-empty."
  }
}

variable "stewardship_audit_interval_seconds" {
  description = "Interval for scheduled steward and maintainer Entra liveness checks."
  type        = number
  default     = 3600

  validation {
    condition     = var.stewardship_audit_interval_seconds >= 60
    error_message = "stewardship_audit_interval_seconds MUST be >= 60."
  }
}

# ---------------------------------------------------------------------------
# Prediction case history - private versioned Blob artifacts.
# ---------------------------------------------------------------------------
variable "enable_case_history" {
  description = "Provision durable private case-history artifact storage and wire it into the core Pantheon runtime."
  type        = bool
  default     = true
}

variable "case_history_replication_type" {
  description = "StorageV2 standard replication type for case-history artifacts."
  type        = string
  default     = "ZRS"
}

variable "case_history_retention_days" {
  description = "Queryable case-history retention exposed to the runtime."
  type        = number
  default     = 30

  validation {
    condition     = var.case_history_retention_days >= 7
    error_message = "case_history_retention_days MUST be >= 7."
  }
}

variable "case_history_deletion_days" {
  description = "Deletion due date offset for case-history artifacts and indexes."
  type        = number
  default     = 30

  validation {
    condition     = var.case_history_deletion_days >= var.case_history_retention_days
    error_message = "case_history_deletion_days MUST be >= case_history_retention_days."
  }
}

variable "case_history_version_retention_days" {
  description = "Retention for superseded Blob versions after application-level deletion."
  type        = number
  default     = 30

  validation {
    condition     = var.case_history_version_retention_days >= var.case_history_deletion_days
    error_message = "case_history_version_retention_days MUST be >= case_history_deletion_days."
  }
}

# ---------------------------------------------------------------------------
# Operational history - private, versioned Blob archive.
# ---------------------------------------------------------------------------
variable "enable_operational_history" {
  description = "Provision the operational-history archive and its scheduled shadow lifecycle Job."
  type        = bool
  default     = true
}

variable "operational_history_replication_type" {
  description = "StorageV2 standard replication type for operational-history archives."
  type        = string
  default     = "ZRS"
}

variable "operational_history_legacy_deployer_principal_id" {
  description = "Optional prior operational-history deployer object id retained during an additive role handoff."
  type        = string
  default     = ""
}

variable "operational_history_soft_delete_retention_days" {
  description = "Soft-delete retention for operational-history archive blobs and containers."
  type        = number
  default     = 30

  validation {
    condition     = var.operational_history_soft_delete_retention_days >= 7 && var.operational_history_soft_delete_retention_days <= 365
    error_message = "operational_history_soft_delete_retention_days MUST be in [7, 365]."
  }
}

variable "operational_history_version_retention_days" {
  description = "Retention for superseded operational-history Blob versions."
  type        = number
  default     = 90

  validation {
    condition     = var.operational_history_version_retention_days >= var.operational_history_soft_delete_retention_days
    error_message = "operational_history_version_retention_days MUST be >= operational_history_soft_delete_retention_days."
  }
}

# ---------------------------------------------------------------------------
# Rule-catalog collector snapshot storage - private versioned Blob mirror of
# verified source snapshots (see rule_watcher_job.tf). Reuses the same
# generic private-Blob module as case-history storage; distinct account and
# container - watcher snapshots and prediction case history are unrelated
# domains that happen to share a secure storage pattern.
# ---------------------------------------------------------------------------
variable "enable_rule_catalog_snapshot_storage" {
  description = "Provision durable private Blob storage for the rule-catalog watcher's collected source snapshots and wire it into the rule-watcher job."
  type        = bool
  default     = false
}

variable "rule_catalog_snapshot_replication_type" {
  description = "StorageV2 standard replication type for rule-catalog collector snapshots."
  type        = string
  default     = "ZRS"
}

variable "rule_catalog_snapshot_retention_days" {
  description = "Soft-delete retention for durably mirrored rule-catalog collector snapshots."
  type        = number
  default     = 30

  validation {
    condition     = var.rule_catalog_snapshot_retention_days >= 7
    error_message = "rule_catalog_snapshot_retention_days MUST be >= 7."
  }
}

variable "rule_catalog_snapshot_version_retention_days" {
  description = "Retention for superseded rule-catalog snapshot Blob versions."
  type        = number
  default     = 90

  validation {
    condition = (
      var.rule_catalog_snapshot_version_retention_days >= var.rule_catalog_snapshot_retention_days
    )
    error_message = "rule_catalog_snapshot_version_retention_days MUST be >= rule_catalog_snapshot_retention_days."
  }
}

# ---------------------------------------------------------------------------
# Governed document ingestion - production gateway + ADLS Gen2 HNS.
# ---------------------------------------------------------------------------
variable "enable_document_ingestion" {
  description = "Provision the production ingestion gateway, ClamAV sidecar, ADLS Gen2 HNS storage, private endpoints, and dedicated Managed Identity."
  type        = bool
  default     = false
}

variable "enable_document_ingestion_workloads" {
  description = "Provision the document-ingestion Container Apps and migration Job. Set false only for a Hub-managed installation whose separately reviewed bundle owns those workloads."
  type        = bool
  default     = true
}

variable "enable_document_intelligence" {
  description = "Provision a Terraform-owned Azure AI Document Intelligence account, diagnostics, and optional private endpoint for OCR."
  type        = bool
  default     = false
}

variable "document_ocr_provider" {
  description = "Effective document OCR provider. Azure requires a Terraform-owned or complete external Document Intelligence binding."
  type        = string
  default     = "local_python"

  validation {
    condition     = contains(["local_python", "azure_document_intelligence"], var.document_ocr_provider)
    error_message = "document_ocr_provider MUST be local_python or azure_document_intelligence."
  }
}

variable "ingestion_image" {
  description = "FDAI runtime image containing the serve extra. Empty falls back to core_image."
  type        = string
  default     = ""
}

variable "ingestion_migration_image" {
  description = "Optional digest-pinned image for the document-ingestion schema migration job. Empty reuses ingestion_image."
  type        = string
  default     = ""

  validation {
    condition     = var.ingestion_migration_image == "" || can(regex("@sha256:[0-9a-f]{64}$", var.ingestion_migration_image))
    error_message = "ingestion_migration_image must be empty or an image reference pinned by sha256 digest."
  }
}

variable "clamav_image" {
  description = "ClamAV sidecar image. Pin by digest for production."
  type        = string
  default     = "clamav/clamav:stable"
}

variable "ingestion_cors_allow_origins" {
  description = "Comma-separated exact console origins allowed to call the ingestion gateway."
  type        = string
  default     = ""
}

variable "ingestion_embedding_capability" {
  description = "Resolved Azure OpenAI embedding capability used for document indexing."
  type        = string
  default     = "t1.embedding"
}

variable "document_ocr_endpoint" {
  description = "Optional external Azure Document Intelligence endpoint for image OCR. Mutually exclusive with enable_document_intelligence. Empty keeps image metadata only."
  type        = string
  default     = ""
}

variable "document_ocr_resource_id" {
  description = "External Azure resource id matching document_ocr_endpoint for ingestion identity RBAC. Mutually exclusive with enable_document_intelligence."
  type        = string
  default     = ""
}

variable "document_ocr_operation_timeout_seconds" {
  description = "Total bounded time for one Azure Document Intelligence OCR operation."
  type        = number
  default     = 180

  validation {
    condition     = var.document_ocr_operation_timeout_seconds > 0 && var.document_ocr_operation_timeout_seconds <= 1800
    error_message = "document_ocr_operation_timeout_seconds MUST be in (0, 1800]."
  }
}

variable "document_storage_replication_type" {
  description = "ADLS Gen2 standard replication type."
  type        = string
  default     = "ZRS"
}

variable "document_soft_delete_retention_days" {
  type    = number
  default = 30
}

variable "document_quarantine_retention_days" {
  type    = number
  default = 30
}

variable "document_derived_cool_after_days" {
  type    = number
  default = 30
}

variable "document_max_file_size_bytes" {
  type    = number
  default = 26214400
}

variable "document_max_batch_count" {
  type    = number
  default = 10
}

variable "document_chunk_max_chars" {
  type    = number
  default = 1200
}

variable "document_chunk_overlap" {
  type    = number
  default = 150
}

variable "document_indexing_stage_timeout_seconds" {
  description = "Deadline in seconds for each artifact, index, and ready-consumer operation."
  type        = number
  default     = 90

  validation {
    condition     = var.document_indexing_stage_timeout_seconds > 0
    error_message = "document_indexing_stage_timeout_seconds must be positive."
  }
}

variable "document_policy_version" {
  type    = string
  default = "prod-policy-v1"
}

variable "document_collections" {
  description = "Comma-separated governed collection ids accepted by the ingestion gateway."
  type        = string
  default     = "shared-knowledge"
}

variable "sharepoint_connector_enabled" {
  description = "Enable the FDAI-native cross-tenant SharePoint connector."
  type        = bool
  default     = false
}

variable "sharepoint_connector_id" {
  description = "Deployment-owned logical id for the SharePoint connector."
  type        = string
  default     = ""
}

variable "sharepoint_target_tenant_id" {
  description = "Microsoft 365 tenant id that hosts the target SharePoint site."
  type        = string
  default     = ""
}

variable "sharepoint_client_id" {
  description = "M365-tenant application client id that trusts the Azure ingestion UAMI."
  type        = string
  default     = ""
}

variable "sharepoint_site_id" {
  description = "Deployment-owned Microsoft Graph site id."
  type        = string
  default     = ""
}

variable "sharepoint_drive_id" {
  description = "Deployment-owned Microsoft Graph drive id."
  type        = string
  default     = ""
}

variable "sharepoint_collection_id" {
  description = "Server-owned governed collection for connector imports."
  type        = string
  default     = ""
}

variable "sharepoint_access_descriptor_ref" {
  description = "Server-owned access descriptor for connector imports."
  type        = string
  default     = ""
}

variable "sharepoint_reader_groups" {
  description = "Comma-separated FDAI reader groups inherited by connector imports."
  type        = string
  default     = ""
}

variable "sharepoint_retention_policy_version" {
  description = "Retention policy version applied to connector imports."
  type        = string
  default     = ""
}

variable "sharepoint_purposes" {
  description = "Comma-separated document purposes applied to connector imports."
  type        = string
  default     = "knowledge_base"
}

variable "sharepoint_download_host_suffixes" {
  description = "Comma-separated HTTPS host suffixes allowed for Graph content redirects."
  type        = string
  default     = ".sharepoint.com"
}

variable "ingestion_min_replicas" {
  description = "Minimum replicas for the public ingestion API role."
  type        = number
  default     = 1
}

variable "ingestion_max_replicas" {
  description = "Maximum replicas for the public ingestion API role."
  type        = number
  default     = 1

  validation {
    condition     = var.ingestion_max_replicas >= 1 && var.ingestion_max_replicas >= var.ingestion_min_replicas
    error_message = "ingestion_max_replicas MUST be positive and at least ingestion_min_replicas."
  }
}

variable "ingestion_api_cpu" {
  description = "CPU cores assigned to each ingestion API replica."
  type        = number
  default     = 1
}

variable "ingestion_api_memory" {
  description = "Memory assigned to each ingestion API replica."
  type        = string
  default     = "2Gi"
}

variable "ingestion_worker_min_replicas" {
  description = "Minimum replicas for the internal ingestion worker role."
  type        = number
  default     = 1

  validation {
    condition     = var.ingestion_worker_min_replicas >= 1
    error_message = "ingestion_worker_min_replicas MUST remain at least 1 until a Kafka wake-up scaler is verified."
  }
}

variable "ingestion_worker_max_replicas" {
  description = "Maximum replicas for the internal ingestion worker role; increase only after live durable-claim smoke checks."
  type        = number
  default     = 1

  validation {
    condition     = var.ingestion_worker_max_replicas >= 1 && var.ingestion_worker_max_replicas >= var.ingestion_worker_min_replicas
    error_message = "ingestion_worker_max_replicas MUST be positive and at least ingestion_worker_min_replicas."
  }
}

variable "ingestion_worker_cpu" {
  description = "CPU cores assigned to each ingestion worker replica, excluding ClamAV."
  type        = number
  default     = 1

  validation {
    condition     = var.ingestion_worker_cpu > 0
    error_message = "ingestion_worker_cpu MUST be positive."
  }
}

variable "ingestion_worker_memory" {
  description = "Memory assigned to each ingestion worker replica, excluding ClamAV."
  type        = string
  default     = "2Gi"
}

variable "ingestion_worker_scale_out_verified" {
  description = "Acknowledge that restart, redelivery, DLQ, and multi-worker durable-claim smoke checks passed before production scale-out."
  type        = bool
  default     = false
}

variable "ingestion_cohost_worker" {
  description = "Retired compatibility input. The ingestion API and worker deploy only as independent services."
  type        = bool
  default     = false

  validation {
    condition     = !var.ingestion_cohost_worker
    error_message = "ingestion cohost mode is retired; deploy the independent API and worker services."
  }
}

# ---------------------------------------------------------------------------
# Hardening knobs (root-exposed; default to the day-zero/dev posture so the
# live env is unchanged, tighten for staging/prod via tfvars). See the
# production-hardening checklist in docs/roadmap/deployment/deploy-and-onboard.md.
# ---------------------------------------------------------------------------
variable "kv_purge_protection_enabled" {
  description = "Key Vault purge protection. IRREVERSIBLE once true; prod should set it, dev leaves false so a tear-down does not wait out the purge window."
  type        = bool
  default     = false
}

variable "kv_soft_delete_retention_days" {
  description = "Key Vault soft-delete retention (7-90). Raise for prod."
  type        = number
  default     = 7
}

variable "postgres_backup_retention_days" {
  description = "Postgres Flexible backup retention (7-35). Raise for prod."
  type        = number
  default     = 7
}

variable "postgres_geo_redundant_backup" {
  description = "Postgres geo-redundant (paired-region) backup. Adds cost; prod default true once RTO/RPO is signed off."
  type        = bool
  default     = false
}

variable "postgres_high_availability_mode" {
  description = "PostgreSQL Flexible HA mode. Production requires ZoneRedundant."
  type        = string
  default     = "Disabled"

  validation {
    condition     = contains(["Disabled", "SameZone", "ZoneRedundant"], var.postgres_high_availability_mode)
    error_message = "postgres_high_availability_mode must be Disabled, SameZone, or ZoneRedundant."
  }
}

variable "acr_sku" {
  description = "Container Registry SKU (Basic | Standard | Premium). Premium unlocks private endpoints + geo-replication for prod."
  type        = string
  default     = "Basic"
  validation {
    condition     = contains(["Basic", "Standard", "Premium"], var.acr_sku)
    error_message = "acr_sku must be one of: Basic, Standard, Premium."
  }
}

variable "enable_resource_locks" {
  description = "Optionally place a CanNotDelete management lock on the resource group. Standard FDAI profiles keep this false so teardown and recreation remain available."
  type        = bool
  default     = false
}

variable "monthly_budget_amount" {
  description = "Monthly cost budget for the resource group (in the billing currency). 0 disables the budget. Alerts fire at 90% actual + 100% forecast to budget_alert_emails."
  type        = number
  default     = 0
}

variable "budget_alert_emails" {
  description = "Email addresses that receive cost-budget alerts. Empty disables notifications even when a budget amount is set."
  type        = list(string)
  default     = []
}

variable "enable_arg_uami_pool" {
  description = "Opt-in Hub-subscription UAMI pool (1..=20 read-only Reader identities) for sharded multi-subscription Azure Resource Graph 5-second change detection."
  type        = bool
  default     = false
}

variable "arg_uami_pool_count" {
  description = "Number of Hub ARG Reader UAMIs to provision when enable_arg_uami_pool is true (1..=20)."
  type        = number
  default     = 20

  validation {
    condition     = var.arg_uami_pool_count >= 1 && var.arg_uami_pool_count <= 20
    error_message = "arg_uami_pool_count must be between 1 and 20 (MAX_ARG_UAMI_POOL_SIZE)."
  }
}

variable "arg_uami_target_subscription_scopes" {
  description = "List of target Azure subscription scopes (/subscriptions/<guid>) granted read-only Reader RBAC across the sharded ARG UAMI pool."
  type        = list(string)
  default     = []

  validation {
    condition     = alltrue([for s in var.arg_uami_target_subscription_scopes : startswith(s, "/subscriptions/")])
    error_message = "Every entry in arg_uami_target_subscription_scopes must start with /subscriptions/."
  }
}

variable "app_vnet_name" {
  description = "Optional app (spoke) VNet name. Null keeps the generated vnet-<workload>-<env>-<region> name."
  type        = string
  default     = null

  validation {
    condition     = var.app_vnet_name == null || can(regex("^[A-Za-z0-9]([A-Za-z0-9._-]{0,62}[A-Za-z0-9])?$", var.app_vnet_name))
    error_message = "app_vnet_name must be null or 1-64 characters starting/ending with alphanumeric ([A-Za-z0-9._-])."
  }
}

variable "app_vnet_address_space" {
  description = "App (spoke) VNet CIDR. Must not overlap the ops hub VNet. Default /24 uses a compact subnet layout (supports both ACA and AKS Overlay); /22 or larger gives the roomy layout."
  type        = string
  default     = "10.60.0.0/24"

  validation {
    condition = (
      can(cidrsubnet(var.app_vnet_address_space, 0, 0)) &&
      try(cidrsubnet(var.app_vnet_address_space, 0, 0) == var.app_vnet_address_space, false) &&
      can(regex("^(10\\.|172\\.(1[6-9]|2[0-9]|3[01])\\.|192\\.168\\.)", var.app_vnet_address_space)) &&
      try(tonumber(split("/", var.app_vnet_address_space)[1]) >= 16 && tonumber(split("/", var.app_vnet_address_space)[1]) <= 24, false)
    )
    error_message = "app_vnet_address_space must be a canonical RFC1918 private IPv4 CIDR between /16 and /24."
  }
}

variable "app_vnet_aks_address_space" {
  description = "Optional secondary VNet CIDR reserved for AKS when separate from app_vnet_address_space. Null keeps AKS subnets inside app_vnet_address_space."
  type        = string
  default     = null

  validation {
    condition = var.app_vnet_aks_address_space == null || (
      can(cidrsubnet(var.app_vnet_aks_address_space, 0, 0)) &&
      try(cidrsubnet(var.app_vnet_aks_address_space, 0, 0) == var.app_vnet_aks_address_space, false) &&
      can(regex("^(10\\.|172\\.(1[6-9]|2[0-9]|3[01])\\.|192\\.168\\.)", var.app_vnet_aks_address_space)) &&
      try(tonumber(split("/", var.app_vnet_aks_address_space)[1]) >= 16 && tonumber(split("/", var.app_vnet_aks_address_space)[1]) <= 26, false)
    )
    error_message = "app_vnet_aks_address_space must be null or a canonical RFC1918 private IPv4 CIDR between /16 and /26."
  }
}

# -----------------------------------------------------------------------
# Mandatory Security Monitoring Baseline (Opt-in root wiring)
# -----------------------------------------------------------------------

variable "enable_mandatory_35_monitoring" {
  description = "Provision FDAI's mandatory Azure security monitoring baseline (35 core and 15 extended controls: Activity Log alerts, Scheduled Query Rules v2, optional EX-06 runbook/Defender/Policy) and run it in Core. Requires enable_monitoring = true. Off by default because the alert rules are billable and count against the subscription's alert quota; the mandatory_35_monitoring_readiness_warnings output reports when it is off."
  type        = bool
  default     = false
  nullable    = false
}

variable "teams_webhook_url" {
  description = "Microsoft Teams Workflows webhook URL for real-time security alerts (Section 3 #5). Supply via CI secret / Key Vault."
  type        = string
  default     = ""
  sensitive   = true
}

variable "security_sms_receivers" {
  description = "SMS receivers attached to the security_critical Action Group for High-priority alerts (Section 3 #5)."
  type = list(object({
    name         = string
    country_code = string
    phone_number = string
  }))
  default   = []
  sensitive = true
}

variable "mandatory_direct_sms_for_contextual_high" {
  description = "When true, contextual High-priority Activity Log alerts also page SMS directly in addition to the FDAI filter intake."
  type        = bool
  default     = false
}

variable "mandatory_cicd_caller_allowlist" {
  description = "Approved CI/CD service principal callers for mandatory monitoring drift and deployment alerts."
  type        = list(string)
  default     = []
}

variable "mandatory_allowed_key_callers" {
  description = "Approved callers for publishing credentials, Function host keys, AOAI keys, and Storage keys (AL-02/03/04/19/21, P5-08)."
  type        = list(string)
  default     = []
}

variable "mandatory_allowed_observer_principals" {
  description = "Approved read-only FDAI observer Managed Identity principals exempt from AL-03 appsettings/list noise (P5-08)."
  type        = list(string)
  default     = []
}

variable "mandatory_allowed_rbac_callers" {
  description = "Approved human/automation callers allowed to assign privileged RBAC roles during KST business hours (AL-06, P5-08)."
  type        = list(string)
  default     = []
}

variable "mandatory_approved_aoai_model_max_capacity" {
  description = "Approved Azure OpenAI model name -> max SKU capacity map for AL-20 deployment governance (P5-08)."
  type        = map(number)
  default     = {}
}

variable "mandatory_approved_aoai_skus" {
  description = "Approved Azure OpenAI deployment SKU names for AL-20, for example Standard or GlobalStandard. An empty list does not enforce the SKU."
  type        = list(string)
  default     = []
}

variable "mandatory_approved_slot_names" {
  description = "Approved non-restore App Service deployment slot names for AL-09 and PQ-02 (P5-08)."
  type        = list(string)
  default     = []
}

variable "mandatory_approved_webjobs" {
  description = "Approved App Service WebJob names exempt from PQ-03 unauthorized WebJob alerts (P5-08)."
  type        = list(string)
  default     = []
}

variable "mandatory_allowed_disk_export_callers" {
  description = "Approved callers that may issue disk, snapshot, or restore point export links (al-22), for example a backup service principal."
  type        = list(string)
  default     = []
}

variable "mandatory_high_cost_vm_size_prefixes" {
  description = "Lowercase VM size prefixes treated as GPU or high-cost compute (al-31)."
  type        = list(string)
  default     = ["standard_n", "standard_m", "standard_hb", "standard_hc", "standard_hx"]

  validation {
    condition     = alltrue([for p in var.mandatory_high_cost_vm_size_prefixes : trimspace(p) != "" && p == lower(p)])
    error_message = "mandatory_high_cost_vm_size_prefixes entries must be non-empty and lowercase (an empty prefix would match every VM size)."
  }
}

variable "mandatory_approved_high_cost_compute_callers" {
  description = "Approved callers that may create GPU or high-cost compute (al-31)."
  type        = list(string)
  default     = []
}

variable "mandatory_min_log_retention_days" {
  description = "Lowest accepted Log Analytics retention in days; a workspace or table set below it is a violation (al-32)."
  type        = number
  default     = 30

  validation {
    condition     = var.mandatory_min_log_retention_days >= 1 && var.mandatory_min_log_retention_days <= 4383 && floor(var.mandatory_min_log_retention_days) == var.mandatory_min_log_retention_days
    error_message = "mandatory_min_log_retention_days must be a whole number between 1 and 4383."
  }
}

variable "mandatory_mass_delete_threshold_10m" {
  description = "Distinct resources one caller may delete within 10 minutes before the mass-deletion control fires (ex-12); used by the FDAI engine and the native scheduled query."
  type        = number
  default     = 20

  validation {
    condition     = var.mandatory_mass_delete_threshold_10m >= 2 && var.mandatory_mass_delete_threshold_10m <= 1000 && floor(var.mandatory_mass_delete_threshold_10m) == var.mandatory_mass_delete_threshold_10m
    error_message = "mandatory_mass_delete_threshold_10m must be a whole number between 2 and 1000."
  }
}

variable "mandatory_allowed_kv_caller_oids" {
  description = "Approved Key Vault service/platform caller OIDs exempt from ex-09 new-caller alerts."
  type        = list(string)
  default     = []
}

variable "mandatory_known_stopped_app_resource_ids" {
  description = "Optional ARG-synced list of long-stopped App Service / slot ARM resource IDs (>90d stopped) included in PQ-01a."
  type        = list(string)
  default     = []
}

variable "mandatory_allowed_egress_domains" {
  description = "Extra outbound addresses that ex-04 leaves alone; a name also covers its subdomains. The installation's own services and the Microsoft platform hosts are added automatically. Do not list a shared suffix such as windows.net, azure.com or azurecr.io, because it also allows storage and services of strangers. Microsoft Graph is listed because FDAI itself calls it."
  type        = list(string)
  default     = ["graph.microsoft.com"]
}

variable "mandatory_allowed_egress_cidrs" {
  description = "Approved outbound IPv4 CIDRs for EX-04 VNet Flow Log (NTANetAnalytics) filtering."
  type        = list(string)
  default     = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"]
}

variable "mandatory_azure_internal_ip_cidrs" {
  description = "Internal RFC1918 / Azure private IPv4 CIDRs excluded from EX-08 new-SP external warmup alerts (P5-02)."
  type        = list(string)
  default     = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"]
}

variable "mandatory_break_glass_upns" {
  description = "Designated emergency Break-Glass account UPNs monitored with highest priority in EX-02."
  type        = list(string)
  default     = []
}

variable "mandatory_monitored_aoai_resource_ids" {
  description = "Additional map of logical key -> Azure OpenAI account ARM IDs monitored by EX-10 and EX-06."
  type        = map(string)
  default     = {}
}

variable "mandatory_monitored_app_service_plan_ids" {
  description = "Optional map of logical key -> App Service Plan ARM IDs monitored by EX-06 CPU spike alerts."
  type        = map(string)
  default     = {}
}

variable "enable_mandatory_cost_containment_runbook" {
  description = "Provision the EX-06 governed cost-spike containment Automation Account and PowerShell 7.2 runbook (DryRun default)."
  type        = bool
  default     = true
}

variable "enable_mandatory_cost_runbook_rbac" {
  description = "Assign the least-privilege Custom RBAC role (no Delete actions) to the EX-06 Automation Account Managed Identity."
  type        = bool
  default     = false
}

variable "enable_mandatory_defender_baseline" {
  description = "Manage subscription-wide Defender for Cloud plans and optional Continuous Export (EX-11)."
  type        = bool
  default     = false
}

variable "enable_defender_appservices_plan" {
  description = "Enable Defender for App Service Standard plan (verify per-instance cost before enabling)."
  type        = bool
  default     = false
}

variable "enable_defender_ai_plan" {
  description = "Enable Defender for AI Services Standard plan (verify consumption pricing before enabling)."
  type        = bool
  default     = false
}

variable "enable_defender_alert_export" {
  description = "Enable Continuous Export of High/Medium Defender alerts to Log Analytics."
  type        = bool
  default     = false
}

variable "enable_mandatory_azure_policy_baseline" {
  description = "Deploy subscription-wide Mandatory Monitoring Azure Policy Initiative (DINE diagnostics + Audit/Deny guardrails)."
  type        = bool
  default     = false
}

variable "mandatory_policy_enforcement_mode" {
  description = "Effect for preventive Mandatory Monitoring Azure Policies: Audit (default) or Deny."
  type        = string
  default     = "Audit"

  validation {
    condition     = contains(["Audit", "Deny"], var.mandatory_policy_enforcement_mode)
    error_message = "mandatory_policy_enforcement_mode must be 'Audit' or 'Deny'."
  }
}

variable "mandatory_allowed_ai_regions" {
  description = "Approved Azure regions for AOAI / Cognitive Services enforced by Azure Policy (AL-08)."
  type        = list(string)
  default     = ["koreacentral", "westus2", "eastus2"]
}

variable "enable_mandatory_subscription_budget" {
  description = "Opt-in toggle to provision a subscription consumption budget alert (mandatory_budget_forecast_thresholds Forecasted, default 50/80/100%, plus 100% Actual) feeding EX-06 RiskGate."
  type        = bool
  default     = false
}

variable "mandatory_monthly_budget_amount" {
  description = "Monthly subscription budget ceiling when enable_mandatory_subscription_budget = true."
  type        = number
  default     = 1000
}

variable "mandatory_budget_start_date" {
  description = "Optional first day of the active billing month (YYYY-MM-01T00:00:00Z) for the EX-06 subscription budget; leave empty to default to the active deployment month."
  type        = string
  default     = ""
}

variable "mandatory_budget_contact_emails" {
  description = "Optional contact emails notified alongside the RiskGate Action Group on EX-06 budget thresholds."
  type        = list(string)
  default     = []
}

variable "mandatory_scheduler_enabled" {
  description = "Enable the mandatory monitoring background 3-Lane scheduler/table-health sync in Container Apps when enable_mandatory_35_monitoring = true."
  type        = bool
  default     = true
}

variable "enable_mandatory_alert_eventhub_intake" {
  description = "Deliver Azure Monitor alerts to core through the `mandatory-alerts` Event Hub (Action Group identity -> Event Hub -> Kafka endpoint). Added next to the existing notifying groups, so it cannot silence an alert. Uses the preview Action Group managed identity, hence opt-in. Effective only when enable_mandatory_35_monitoring and enable_monitoring are true."
  type        = bool
  default     = false
}

variable "mandatory_alert_eventhub_verified" {
  description = "Set true only after an Action Group test alert was seen in FDAI (Settings > Integrations > Azure alert intake). Contextual High alerts then go to FDAI for filtering instead of unfiltered to the primary Action Group."
  type        = bool
  default     = false
}

variable "mandatory_webhook_aad_object_id" {
  description = "Optional Entra ID application/SP Object ID for Azure Monitor Action Group aad_auth on FDAI mandatory alert webhooks."
  type        = string
  default     = ""
}

variable "mandatory_webhook_aad_identifier_uri" {
  description = "Optional Entra ID application identifier URI (audience) for Azure Monitor Action Group aad_auth."
  type        = string
  default     = ""
}

variable "mandatory_webhook_aad_tenant_id" {
  description = "Optional Entra ID tenant GUID for Azure Monitor Action Group aad_auth."
  type        = string
  default     = ""
}

variable "mandatory_webhook_token_secret_id" {
  description = "Optional Key Vault secret resource ID backing FDAI_MANDATORY_WEBHOOK_TOKEN for ?code=/X-FDAI-Webhook-Token webhook auth."
  type        = string
  default     = ""
}

variable "mandatory_native_unfiltered_al17_al18_to_critical" {
  description = "When true (default), unfiltered native AL-17/AL-18 Activity Log alerts page the critical Action Group. Set false to route them to the medium Action Group while the filtered KQL rules (pricingTier == Free / allow == true) keep paging critical."
  type        = bool
  default     = true
}

variable "mandatory_logic_app_receiver_resource_id" {
  description = "Optional Logic App ARM ID attached as logic_app_receiver to the security critical and medium Action Groups (Teams Workflows relay). Null = none."
  type        = string
  default     = null
}

variable "mandatory_logic_app_receiver_callback_url" {
  description = "Optional Logic App HTTP trigger callback URL (SAS-signed; supply via CI secret / Key Vault) for the security Action Group logic_app_receiver. Null = none."
  type        = string
  default     = null
  sensitive   = true
}

variable "mandatory_policy_management_group_id" {
  description = "Optional Management Group ARM ID (/providers/Microsoft.Management/managementGroups/<name>) for rolling the Mandatory Monitoring initiative out to every descendant subscription. Null keeps the subscription-scoped assignment."
  type        = string
  default     = null
}

variable "mandatory_enforce_hard_deny_guardrails" {
  description = "Enforce the hard-Deny Azure Policy guardrails (public IPs + Storage shared key, publicNetworkAccess Enabled, Key Vault without purge protection) assigned by the mandatory policy baseline. Default true preserves the existing preventive Deny; set false to explicitly opt out to DoNotEnforce (compliance only)."
  type        = bool
  default     = true
}

variable "mandatory_nsg_open_inbound_policy_effect" {
  description = "Effect for the NSG internet-inbound Allow guardrail in the Mandatory Monitoring initiative: Audit (default), Deny, or Disabled."
  type        = string
  default     = "Audit"

  validation {
    condition     = contains(["Audit", "Deny", "Disabled"], var.mandatory_nsg_open_inbound_policy_effect)
    error_message = "mandatory_nsg_open_inbound_policy_effect must be Audit, Deny, or Disabled."
  }
}

variable "enable_mandatory_activity_log_alert_dine" {
  description = "Include the DeployIfNotExists policy that deploys the mandatory Activity Log Alert set (single-sourced from mandatory-activity-log-alerts) into every subscription in the initiative scope. Requires enable_monitoring for the Action Groups."
  type        = bool
  default     = true
}

variable "mandatory_dine_alert_resource_group_name" {
  description = "Existing resource group name (identical in every target subscription) receiving DINE-deployed Activity Log Alerts. Empty defaults to this deployment's resource group name."
  type        = string
  default     = ""
}

variable "mandatory_activity_log_event_hub_authorization_rule_id" {
  description = "Optional Event Hub authorization rule ARM ID added as a second Activity Log export destination by the DINE policy. Empty = Log Analytics only."
  type        = string
  default     = ""
}

variable "mandatory_activity_log_event_hub_name" {
  description = "Optional Event Hub name for the Activity Log DINE export (applied only when non-empty)."
  type        = string
  default     = ""
}

variable "mandatory_budget_forecast_thresholds" {
  description = "EX-06 subscription budget Forecasted notification thresholds (percent); a 100% Actual notification is always added (Azure max 5)."
  type        = list(number)
  default     = [50, 80, 100]
}

variable "mandatory_monitored_vm_ids" {
  description = "Optional map of logical key -> Virtual Machine ARM IDs monitored by EX-06 dynamic Percentage CPU spike alerts."
  type        = map(string)
  default     = {}
}

variable "budget_forecasted_alert_thresholds" {
  description = "Forecasted notification thresholds (percent) for the opt-in resource-group monthly budget, added alongside the 90% / 100% Actual notifications (Azure max 5 per budget)."
  type        = list(number)
  default     = [50, 80, 100]

  validation {
    condition = (
      length(var.budget_forecasted_alert_thresholds) <= 3 &&
      length(distinct(var.budget_forecasted_alert_thresholds)) == length(var.budget_forecasted_alert_thresholds) &&
      alltrue([for t in var.budget_forecasted_alert_thresholds : t > 0 && t <= 1000])
    )
    error_message = "budget_forecasted_alert_thresholds must hold at most 3 distinct percentages in (0, 1000] (Azure caps a budget at 5 notifications including the two Actual ones)."
  }
}

variable "mandatory_default_rollout_mode" {
  description = "Default promotion mode for every mandatory monitoring rule in the FDAI engine (FDAI_MANDATORY_POLICY_JSON default_rollout_mode): shadow (default; alerts still page at full priority with a [shadow] title tag) or active."
  type        = string
  default     = "shadow"

  validation {
    condition     = contains(["shadow", "active"], var.mandatory_default_rollout_mode)
    error_message = "mandatory_default_rollout_mode must be 'shadow' or 'active'."
  }
}

variable "mandatory_control_rollout_modes" {
  description = "Optional per-control rollout overrides (control id, e.g. fdai.mon.al-07 -> shadow | active) emitted as control_rollout_modes in FDAI_MANDATORY_POLICY_JSON."
  type        = map(string)
  default     = {}

  validation {
    condition     = alltrue([for m in values(var.mandatory_control_rollout_modes) : contains(["shadow", "active"], m)])
    error_message = "mandatory_control_rollout_modes values must be 'shadow' or 'active'."
  }
}

variable "mandatory_log_analytics_workspaces" {
  description = <<-EOT
    Existing customer Log Analytics workspaces that already receive Activity Log / diagnostics
    from customer subscriptions (for example central hub workspaces for 50+ subscriptions). FDAI
    reads them in place: no diagnostic setting is added and no data is copied. Each entry is an
    explicit object so no cross-subscription data-source lookup is needed. The FDAI primary
    workspace (module.log_analytics) is always included first under the reserved key "primary".
    Every mandatory Scheduled Query Rule is created once per listed workspace, and all customer
    ids are emitted (primary first) as FDAI_MANDATORY_WORKSPACE_IDS for the observer.
  EOT
  type = list(object({
    key         = string
    resource_id = string
    customer_id = string
  }))
  default = []

  validation {
    condition     = length(var.mandatory_log_analytics_workspaces) <= 64
    error_message = "mandatory_log_analytics_workspaces supports at most 64 additional workspaces."
  }

  validation {
    condition = alltrue([
      for ws in var.mandatory_log_analytics_workspaces : can(regex("^[a-z0-9][a-z0-9-]{0,23}$", ws.key)) && ws.key != "primary"
    ])
    error_message = "mandatory_log_analytics_workspaces[*].key must be a lowercase slug (^[a-z0-9][a-z0-9-]{0,23}$); \"primary\" is reserved for the FDAI workspace."
  }

  validation {
    condition     = length(distinct([for ws in var.mandatory_log_analytics_workspaces : ws.key])) == length(var.mandatory_log_analytics_workspaces)
    error_message = "mandatory_log_analytics_workspaces[*].key values must be unique."
  }

  validation {
    condition = alltrue([
      for ws in var.mandatory_log_analytics_workspaces :
      can(regex("(?i)^/subscriptions/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/resourceGroups/[^/]+/providers/Microsoft\\.OperationalInsights/workspaces/[^/]+$", ws.resource_id))
    ])
    error_message = "mandatory_log_analytics_workspaces[*].resource_id must be a Log Analytics workspace ARM resource ID."
  }

  validation {
    condition = alltrue([
      for ws in var.mandatory_log_analytics_workspaces :
      can(regex("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$", ws.customer_id))
    ])
    error_message = "mandatory_log_analytics_workspaces[*].customer_id must be the workspace customer id (GUID)."
  }

  validation {
    condition = (
      length(distinct([for ws in var.mandatory_log_analytics_workspaces : lower(ws.resource_id)])) == length(var.mandatory_log_analytics_workspaces) &&
      length(distinct([for ws in var.mandatory_log_analytics_workspaces : lower(ws.customer_id)])) == length(var.mandatory_log_analytics_workspaces)
    )
    error_message = "mandatory_log_analytics_workspaces must not list the same workspace (resource_id or customer_id) twice."
  }
}

variable "mandatory_la_workspace_group_size" {
  description = "Number of workspaces the mandatory observer unions into one Log Analytics query (FDAI_MANDATORY_LA_GROUP_SIZE). The observer isolates an unreadable workspace so it cannot hide results from the readable ones."
  type        = number
  default     = 10

  validation {
    condition     = var.mandatory_la_workspace_group_size >= 1 && var.mandatory_la_workspace_group_size <= 50 && floor(var.mandatory_la_workspace_group_size) == var.mandatory_la_workspace_group_size
    error_message = "mandatory_la_workspace_group_size must be a whole number between 1 and 50."
  }
}

variable "mandatory_assign_workspace_reader" {
  description = "When true, grant the core control plane managed identity the built-in Log Analytics Reader role on each additional workspace in mandatory_log_analytics_workspaces (least privilege; never on the subscription). Leave false when the customer grants the role themselves."
  type        = bool
  default     = false
}
