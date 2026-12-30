# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "name" { type = string }
variable "platform" { type = object({ resource_group_name = string, container_app_environment_id = string, acr_login_server = string, kafka_bootstrap_servers = string }) }
variable "image" { type = string }
variable "identity" {
  type = object({
    transport_resource_id  = string
    transport_client_id    = string
    change_resource_id     = string
    change_client_id       = string
    resilience_resource_id = string
    resilience_client_id   = string
    finops_resource_id     = string
    finops_client_id       = string
  })
  validation {
    condition = alltrue([
      for value in values(var.identity) : trimspace(value) != ""
    ])
    error_message = "Executor identity inputs require transport and all three vertical resource and client IDs."
  }
}
variable "event_topics" { type = object({ command = string, receipt = string, dlq_suffix = string }) }
variable "database" {
  type      = object({ dsn_secret_id = string, host = optional(string, ""), role = string })
  sensitive = true
}
variable "health" { type = object({ port = number, liveness_path = string, readiness_path = string, startup_path = optional(string), interval_seconds = optional(number, 30), timeout_seconds = optional(number, 3), failure_count_threshold = optional(number, 3), startup_failure_count = optional(number, 30) }) }
variable "rollback" { type = object({ strategy = string, previous_image = string, authority_fallback = string, max_unavailable_replicas = optional(number, 0) }) }
variable "runtime_env" { type = string }
variable "authority" { type = object({ cutover = bool, legacy_unbound_transition = optional(bool, false), dev_operations_gateway_url = string, dev_operations_gateway_audience = string }) }
variable "scaling" { type = object({ min_replicas = number, max_replicas = number, cpu = number, memory = string }) }
variable "kubernetes_direct_api" {
  type = object({
    api_server         = string
    cluster_ref        = string
    audience           = string
    ca_pem             = string
    allowed_namespaces = set(string)
  })
  default = null
  validation {
    condition     = var.kubernetes_direct_api == null ? true : var.authority.cutover
    error_message = "Kubernetes binding cannot enable authority cutover."
  }
}
variable "tags" { type = map(string) }
