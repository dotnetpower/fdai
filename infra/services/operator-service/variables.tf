# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "name" {
  description = "Operator service Container App name."
  type        = string

  validation {
    condition     = can(regex("-(operator-api|readapi)$", var.name))
    error_message = "Operator service Container App name must end with -operator-api or the legacy -readapi compatibility suffix."
  }
}
variable "platform" {
  description = "Shared platform outputs supplied by the platform state owner."
  type = object({
    resource_group_name          = string
    container_app_environment_id = string
    acr_login_server             = string
    kafka_bootstrap_servers      = string
  })
}
variable "image" {
  description = "Promoted Operator service OCI image."
  type        = string
}
variable "identity" {
  description = "Read and command workload identities supplied by the identity state owner."
  type = object({
    runtime_resource_id = string
    runtime_client_id   = string
    command_resource_id = string
    command_client_id   = string
    edge_resource_id    = optional(string, "")
    edge_client_id      = optional(string, "")
  })
}
variable "runtime_call_evidence" {
  description = "Exact deployed caller and target Container App Resource IDs for runtime-call evidence."
  type = object({
    caller_resource_id = optional(string, "")
    target_resource_id = optional(string, "")
  })
  default = {}

  validation {
    condition = (
      (trimspace(var.runtime_call_evidence.caller_resource_id) == "" && trimspace(var.runtime_call_evidence.target_resource_id) == "") ||
      (
        var.runtime_call_evidence.caller_resource_id == trimspace(var.runtime_call_evidence.caller_resource_id) &&
        var.runtime_call_evidence.target_resource_id == trimspace(var.runtime_call_evidence.target_resource_id) &&
        can(regex("(?i)^/subscriptions/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/resourceGroups/[^/[:space:]]+/providers/Microsoft\\.App/containerApps/[^/[:space:]]+$", var.runtime_call_evidence.caller_resource_id)) &&
        can(regex("(?i)^/subscriptions/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/resourceGroups/[^/[:space:]]+/providers/Microsoft\\.App/containerApps/[^/[:space:]]+$", var.runtime_call_evidence.target_resource_id)) &&
        lower(var.runtime_call_evidence.caller_resource_id) != lower(var.runtime_call_evidence.target_resource_id)
      )
    )
    error_message = "runtime_call_evidence must be empty or contain distinct exact Container App Resource IDs."
  }
}

variable "operator_request_receipts" {
  description = "Operator-service seed secret and producer identity for authenticated raw operator_request ingress."
  type = object({
    operator_signing_seed_secret_id = optional(string, "")
    producer_id                     = optional(string, "operator-service")
  })
  default = {}
}
variable "llm" {
  description = "Optional Azure OpenAI binding for operator chat. Null leaves chat without a model. The platform grants the Operator runtime identity the Cognitive Services OpenAI User role on its own account."
  type = object({
    endpoint             = string
    deployment_name      = string
    api_version          = optional(string, "2024-10-21")
    narrator_auto_select = optional(bool, false)
  })
  default = null

  validation {
    condition     = var.llm == null || can(regex("^https://[^/?#]+/?$", trimspace(var.llm.endpoint)))
    error_message = "llm.endpoint must be an HTTPS origin without a path, query, or fragment."
  }

  validation {
    condition     = var.llm == null || can(regex("^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$", var.llm.deployment_name))
    error_message = "llm.deployment_name must name one Azure OpenAI deployment."
  }

  validation {
    condition     = var.llm == null || can(regex("^[0-9]{4}-[0-9]{2}-[0-9]{2}(-preview)?$", var.llm.api_version))
    error_message = "llm.api_version must be an Azure OpenAI API version such as 2024-10-21."
  }
}

variable "channel_edge" {
  description = "Optional standalone public channel edge in the Operator distribution. Provider secrets and principal mappings are Key Vault references."
  type = object({
    enabled                         = bool
    name                            = string
    slack_enabled                   = bool
    teams_enabled                   = bool
    principal_scopes_secret_id      = string
    slack_signing_secret_id         = string
    slack_bot_token_secret_id       = string
    slack_team_id                   = string
    slack_principal_map_secret_id   = string
    teams_application_id            = string
    teams_tenant_id                 = string
    teams_principal_map_secret_id   = string
    teams_allowed_service_urls      = string
    teams_jwks_url                  = string
    attachments_enabled             = optional(bool, false)
    attachment_intake_origin        = optional(string, "")
    attachment_intake_audience      = optional(string, "")
    attachment_scratch_dir          = optional(string, "/tmp")
    attachment_max_content_bytes    = optional(number, 26214400)
    slack_files_info_url            = optional(string, "https://slack.com/api/files.info")
    slack_metadata_hosts_json       = optional(string, "[\"slack.com\"]")
    slack_download_hosts_json       = optional(string, "[\"files.slack.com\"]")
    teams_attachment_url_template   = optional(string, "")
    teams_attachment_audience       = optional(string, "")
    teams_attachment_hosts_json     = optional(string, "[]")
    teams_attachment_audiences_json = optional(string, "[]")
    health = object({
      port                    = number
      liveness_path           = string
      readiness_path          = string
      startup_path            = optional(string)
      interval_seconds        = optional(number, 30)
      timeout_seconds         = optional(number, 3)
      failure_count_threshold = optional(number, 3)
      startup_failure_count   = optional(number, 30)
    })
    scaling = object({
      min_replicas = number
      max_replicas = number
      cpu          = number
      memory       = string
    })
  })
  default = {
    enabled                         = false
    name                            = ""
    slack_enabled                   = false
    teams_enabled                   = false
    principal_scopes_secret_id      = ""
    slack_signing_secret_id         = ""
    slack_bot_token_secret_id       = ""
    slack_team_id                   = ""
    slack_principal_map_secret_id   = ""
    teams_application_id            = ""
    teams_tenant_id                 = ""
    teams_principal_map_secret_id   = ""
    teams_allowed_service_urls      = ""
    teams_jwks_url                  = ""
    attachments_enabled             = false
    attachment_intake_origin        = ""
    attachment_intake_audience      = ""
    attachment_scratch_dir          = "/tmp"
    attachment_max_content_bytes    = 26214400
    slack_files_info_url            = "https://slack.com/api/files.info"
    slack_metadata_hosts_json       = "[\"slack.com\"]"
    slack_download_hosts_json       = "[\"files.slack.com\"]"
    teams_attachment_url_template   = ""
    teams_attachment_audience       = ""
    teams_attachment_hosts_json     = "[]"
    teams_attachment_audiences_json = "[]"
    health = {
      port                    = 8014
      liveness_path           = "/health/live"
      readiness_path          = "/health/ready"
      startup_path            = "/health/ready"
      interval_seconds        = 15
      timeout_seconds         = 3
      failure_count_threshold = 3
      startup_failure_count   = 30
    }
    scaling = { min_replicas = 1, max_replicas = 2, cpu = 0.5, memory = "1Gi" }
  }
  validation {
    condition = !var.channel_edge.enabled || (
      var.channel_edge.name != "" &&
      (var.channel_edge.slack_enabled || var.channel_edge.teams_enabled) &&
      var.channel_edge.principal_scopes_secret_id != "" &&
      (!var.channel_edge.slack_enabled || (
        var.channel_edge.slack_signing_secret_id != "" &&
        var.channel_edge.slack_bot_token_secret_id != "" &&
        var.channel_edge.slack_team_id != "" &&
        var.channel_edge.slack_principal_map_secret_id != ""
      )) &&
      (!var.channel_edge.teams_enabled || (
        var.channel_edge.teams_application_id != "" &&
        var.channel_edge.teams_tenant_id != "" &&
        var.channel_edge.teams_principal_map_secret_id != "" &&
        can(jsondecode(var.channel_edge.teams_allowed_service_urls)) &&
        startswith(var.channel_edge.teams_jwks_url, "https://")
      )) &&
      (!var.channel_edge.attachments_enabled || (
        startswith(var.channel_edge.attachment_intake_origin, "https://") &&
        trimspace(var.channel_edge.attachment_intake_audience) != "" &&
        startswith(var.channel_edge.attachment_scratch_dir, "/") &&
        var.channel_edge.attachment_max_content_bytes >= 1 &&
        var.channel_edge.attachment_max_content_bytes <= 1073741824 &&
        (!var.channel_edge.slack_enabled || (
          startswith(var.channel_edge.slack_files_info_url, "https://") &&
          can(jsondecode(var.channel_edge.slack_metadata_hosts_json)) &&
          can(jsondecode(var.channel_edge.slack_download_hosts_json))
        )) &&
        (!var.channel_edge.teams_enabled || (
          strcontains(var.channel_edge.teams_attachment_url_template, "{attachment_id}") &&
          trimspace(var.channel_edge.teams_attachment_audience) != "" &&
          can(jsondecode(var.channel_edge.teams_attachment_hosts_json)) &&
          can(jsondecode(var.channel_edge.teams_attachment_audiences_json))
        ))
      ))
    )
    error_message = "Enabled channel_edge requires at least one complete Slack or Teams provider contract plus principal scopes."
  }
}
variable "hil_callback" {
  description = "Durable A1 callback transport and optional Teams or Slack authority inputs."
  type = object({
    enabled                       = bool
    signing_secret_id             = string
    teams_application_id          = string
    teams_tenant_id               = string
    teams_approval_team_id        = string
    teams_approval_channel_id     = string
    teams_allowed_service_urls    = string
    teams_jwks_url                = string
    teams_principal_map_secret_id = string
    slack_team_id                 = string
    slack_principal_map_secret_id = string
  })
  default = {
    enabled                       = false
    signing_secret_id             = ""
    teams_application_id          = ""
    teams_tenant_id               = ""
    teams_approval_team_id        = ""
    teams_approval_channel_id     = ""
    teams_allowed_service_urls    = ""
    teams_jwks_url                = ""
    teams_principal_map_secret_id = ""
    slack_team_id                 = ""
    slack_principal_map_secret_id = ""
  }
  validation {
    condition = (
      length(compact([
        var.hil_callback.teams_application_id,
        var.hil_callback.teams_tenant_id,
        var.hil_callback.teams_approval_team_id,
        var.hil_callback.teams_approval_channel_id,
        var.hil_callback.teams_allowed_service_urls,
        var.hil_callback.teams_jwks_url,
        var.hil_callback.teams_principal_map_secret_id,
      ])) == 0 ||
      length(compact([
        var.hil_callback.teams_application_id,
        var.hil_callback.teams_tenant_id,
        var.hil_callback.teams_approval_team_id,
        var.hil_callback.teams_approval_channel_id,
        var.hil_callback.teams_allowed_service_urls,
        var.hil_callback.teams_jwks_url,
        var.hil_callback.teams_principal_map_secret_id,
      ])) == 7
      ) && (
      length(compact([
        var.hil_callback.slack_team_id,
        var.hil_callback.slack_principal_map_secret_id,
      ])) == 0 ||
      length(compact([
        var.hil_callback.slack_team_id,
        var.hil_callback.slack_principal_map_secret_id,
      ])) == 2
      ) && (
      !var.hil_callback.enabled || (
        var.hil_callback.signing_secret_id != "" &&
        (
          var.hil_callback.teams_application_id != "" ||
          var.hil_callback.slack_team_id != ""
        )
      )
    )
    error_message = "HIL callback requires a signing secret and at least one complete Teams or Slack authority contract; partial channel configuration is invalid."
  }
}
variable "event_topics" {
  description = "Event Hub entities used for typed operator requests."
  type = object({
    events                         = string
    semantic_requests              = optional(string, "")
    semantic_projections           = optional(string, "")
    semantic_physical              = optional(string, "fdai.pantheon.objects")
    read_investigation_requests    = optional(string, "")
    incident_intervention_requests = optional(string, "operator.incident-intervention.requests")
    read_investigation_completions = optional(string, "core.read-investigation.completions")
    hil_decisions                  = optional(string, "fdai.hil.decisions")
    notification_receipts          = optional(string, "fdai.notifications.delivery-receipts")
  })
}
variable "notification_receipt_secret_id" {
  description = "Platform-owned Key Vault secret id for authenticated notification delivery receipts. Empty leaves the receipt ingress fail-closed."
  type        = string
  sensitive   = true
  default     = ""
}
variable "cost_pseudonym_key_secret_id" {
  description = "Platform-owned Key Vault secret id for the persistent Cost Governance pseudonym key."
  type        = string
  sensitive   = true
  validation {
    condition     = trimspace(nonsensitive(var.cost_pseudonym_key_secret_id)) != ""
    error_message = "cost_pseudonym_key_secret_id must reference the platform-owned key."
  }
}
variable "database" {
  description = "Role-scoped Operator database secret reference."
  type        = object({ dsn_secret_id = string, host = string, role = string })
  sensitive   = true
  validation {
    condition     = trimspace(var.database.host) != ""
    error_message = "database.host must contain the non-secret PostgreSQL endpoint identity."
  }
}
variable "health" {
  description = "Operator HTTP health contract."
  type = object({
    port                    = number
    liveness_path           = optional(string)
    readiness_path          = string
    startup_path            = optional(string)
    interval_seconds        = optional(number, 30)
    timeout_seconds         = optional(number, 3)
    failure_count_threshold = optional(number, 3)
    startup_failure_count   = optional(number, 30)
  })
  default = { port = 8000, liveness_path = null, readiness_path = "/healthz", startup_path = null }
}
variable "rollback" {
  description = "Revision rollback contract consumed by the deployment orchestrator."
  type        = object({ strategy = string, previous_image = string, max_unavailable_replicas = optional(number, 0) })
  validation {
    condition     = contains(["previous-revision", "image-redeploy"], var.rollback.strategy)
    error_message = "rollback.strategy must be previous-revision or image-redeploy."
  }
}
variable "runtime_env" {
  description = "Deployment environment, independent of authority."
  type        = string
  validation {
    condition     = contains(["dev", "staging", "prod"], var.runtime_env)
    error_message = "runtime_env must be dev, staging, or prod."
  }
}
variable "auth" {
  description = "Entra application contract for the Operator HTTPS boundary."
  type        = object({ tenant_id = string, api_audience = string })
  validation {
    condition     = can(regex("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$", var.auth.api_audience))
    error_message = "auth.api_audience must be the fdai-api application (client) ID that v2 access tokens carry as aud, not the api:// App ID URI or the scope string."
  }
}
variable "rbac" {
  description = "Distinct Entra App Role group identifiers for the Operator boundary."
  type = object({
    readers_group_id      = string
    contributors_group_id = string
    approvers_group_id    = string
    owners_group_id       = string
    break_glass_group_id  = string
  })
}
variable "cors_allow_origins" {
  description = "Comma-separated explicit console origins."
  type        = string
}
variable "scaling" {
  description = "Operator replica and resource limits."
  type        = object({ min_replicas = number, max_replicas = number, cpu = number, memory = string })
  default     = { min_replicas = 1, max_replicas = 1, cpu = 0.5, memory = "1Gi" }
}
variable "tags" {
  description = "Deployment-supplied generic resource tags."
  type        = map(string)
  default     = {}
}
