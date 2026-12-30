# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "kubeconfig_path" {
  description = "Private kubeconfig created by the managed deployment host."
  type        = string
}

variable "namespace" {
  description = "Namespace dedicated to FDAI workloads."
  type        = string
  default     = "fdai-runtime"
}

variable "hub_managed" {
  description = "True when the Lifecycle Agent owns this namespace's workloads. The Executor then binds no Kubernetes-effect role in the FDAI namespace, so it cannot patch or delete the Hub-managed Deployments; scale targets in other namespaces stay bound."
  type        = bool
  default     = false
  nullable    = false
}

variable "executor_external_scale_targets" {
  description = "Explicit existing namespaces and exact Deployment names eligible for Thor-owned scale-only RBAC. Empty by default; requires separate plan approval and revocation."
  type        = map(set(string))
  default     = {}
  nullable    = false

  validation {
    condition = length(var.executor_external_scale_targets) <= 16 && alltrue([
      for namespace, names in var.executor_external_scale_targets :
      can(regex("^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$", namespace)) &&
      namespace != var.namespace && namespace != "default" && !startswith(namespace, "kube-") &&
      length(names) >= 1 && length(names) <= 16 && alltrue([
        for name in names : can(regex("^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$", name))
      ])
    ])
    error_message = "External scale targets require up to 16 non-system, non-runtime namespaces with 1 to 16 exact DNS-label Deployment names each."
  }
}

variable "tenant_id" {
  description = "Microsoft Entra tenant used for workload identity."
  type        = string
}

variable "oidc_issuer_url" {
  description = "AKS OIDC issuer used by federated identity credentials."
  type        = string
}

variable "key_vault_name" {
  description = "Key Vault name used by the managed CSI provider."
  type        = string
}

variable "browser_gateway" {
  description = "Optional APIM Consumption gateway for browser-facing AKS services."
  type = object({
    enabled              = optional(bool, true)
    resource_group_name  = string
    location             = string
    workload             = string
    environment          = string
    region_short         = string
    resource_name_suffix = string
    backend_nsg_id       = optional(string, "")
    publisher_name       = optional(string, "FDAI")
    publisher_email      = optional(string, "operator@example.com")
  })
  default  = null
  nullable = true

  validation {
    condition = var.browser_gateway == null ? true : (
      can(regex("^[a-z][a-z0-9-]{1,30}$", var.browser_gateway.workload)) &&
      can(regex("^[a-z][a-z0-9-]{1,15}$", var.browser_gateway.environment)) &&
      can(regex("^[a-z0-9]{2,12}$", var.browser_gateway.region_short)) &&
      can(regex("^[a-z0-9]{6}$", var.browser_gateway.resource_name_suffix)) &&
      can(regex("^[a-z0-9]+(?:[a-z0-9-]*[a-z0-9])?$", var.browser_gateway.resource_group_name)) &&
      can(regex("^[a-z0-9]+(?:[a-z0-9-]*[a-z0-9])?$", var.browser_gateway.location)) &&
      can(regex("^[^@[:space:]]+@[^@[:space:]]+[.][^@[:space:]]+$", var.browser_gateway.publisher_email)) &&
      length("apim-${var.browser_gateway.workload}-${var.browser_gateway.environment}-${var.browser_gateway.region_short}-${var.browser_gateway.resource_name_suffix}") <= 50 &&
      (
        !var.browser_gateway.enabled ? (
          var.browser_gateway.backend_nsg_id == "" ||
          can(regex("^/subscriptions/[0-9a-fA-F-]+/resourceGroups/[^/]+/providers/Microsoft[.]Network/networkSecurityGroups/[^/]+$", var.browser_gateway.backend_nsg_id))
        ) :
        can(regex("^/subscriptions/[0-9a-fA-F-]+/resourceGroups/[^/]+/providers/Microsoft[.]Network/networkSecurityGroups/[^/]+$", var.browser_gateway.backend_nsg_id))
      )
    )
    error_message = "browser_gateway requires portable CAF naming tokens, a publisher email, and a non-empty Azure NSG resource ID when enabled."
  }

  validation {
    condition = var.browser_gateway == null ? true : (
      !var.browser_gateway.enabled ? true : try(
        var.workloads["operator-service"].external &&
        var.workloads["document-ingestion-api"].external &&
        coalesce(var.workloads["operator-service"].service_port, var.workloads["operator-service"].port) == 80 &&
        coalesce(var.workloads["document-ingestion-api"].service_port, var.workloads["document-ingestion-api"].port) == 80 &&
        can(regex("^[0-9a-fA-F-]{36}$", var.workloads["operator-service"].environment["FDAI_API_AUDIENCE"])) &&
        can(regex("^https://[^/?#:]+$", var.workloads["operator-service"].environment["FDAI_OPERATOR_API_CORS_ALLOW_ORIGINS"])) &&
        var.workloads["document-ingestion-api"].environment["FDAI_INGESTION_CORS_ALLOW_ORIGINS"] ==
        var.workloads["operator-service"].environment["FDAI_OPERATOR_API_CORS_ALLOW_ORIGINS"],
        false,
      )
    )
    error_message = "browser_gateway requires external Operator and ingestion workloads on Service port 80 with one GUID API audience and the same exact HTTPS Console CORS origin."
  }
}

variable "workloads" {
  description = "Runtime-neutral FDAI service specifications."
  type = map(object({
    component            = string
    source_commit        = string
    image                = string
    identity_resource_id = string
    identity_client_id   = string
    additional_identities = optional(map(object({
      resource_id = string
      client_id   = string
    })), {})
    command                 = list(string)
    args                    = optional(list(string), [])
    replicas                = number
    max_replicas            = number
    cpu                     = string
    memory                  = string
    port                    = number
    service_port            = optional(number)
    external                = optional(bool, false)
    readiness_path          = string
    liveness_path           = string
    fs_group                = optional(number)
    identity_bridge_enabled = optional(bool, false)
    environment             = map(string)
    secret_environment      = optional(map(string), {})
    sidecars = optional(map(object({
      image        = string
      command      = optional(list(string), [])
      args         = optional(list(string), [])
      cpu          = string
      memory       = string
      port         = number
      run_as_user  = optional(number)
      run_as_group = optional(number)
      init = optional(object({
        name              = string
        command           = list(string)
        args              = optional(list(string), [])
        image_pull_policy = optional(string, "Always")
        run_as_user       = number
        run_as_group      = number
        writable_path     = string
        mount_path        = string
      }))
      writable_paths = optional(map(object({
        mount_path = string
        size_limit = string
      })), {})
    })), {})
  }))

  validation {
    condition = alltrue([
      for workload in values(var.workloads) :
      workload.replicas >= 1 && workload.max_replicas >= workload.replicas &&
      can(regex("^[0-9a-f]{40}$", workload.source_commit)) &&
      can(regex("^[a-z0-9.-]+(?::[0-9]+)?/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$", workload.image)) &&
      workload.port >= 1 && workload.port <= 65535 &&
      coalesce(workload.service_port, workload.port) >= 1 &&
      coalesce(workload.service_port, workload.port) <= 65535 && alltrue([
        for sidecar_name, sidecar in workload.sidecars :
        can(regex("^[a-z][a-z0-9-]{0,62}$", sidecar_name)) &&
        can(regex("^[a-z0-9.-]+(?::[0-9]+)?/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$", sidecar.image)) &&
        sidecar.port >= 1 && sidecar.port <= 65535 &&
        (sidecar.init == null ? true : contains(["Always", "IfNotPresent"], sidecar.init.image_pull_policy)) &&
        (sidecar.init == null ? true : contains(keys(sidecar.writable_paths), sidecar.init.writable_path))
      ])
    ])
    error_message = "Every workload requires an exact source commit, digest-pinned images, valid scaling bounds, and a valid port."
  }
}

variable "code_security_worker" {
  description = "Optional dedicated scanner-image worker; null leaves code-security automation unbound."
  type = object({
    source_commit           = string
    image                   = string
    scanner_job_image       = string
    scanner_namespace       = string
    identity_resource_id    = string
    identity_client_id      = string
    database_secret_name    = string
    database_host           = string
    database_role           = optional(string, "fdai_code_security_worker")
    kafka_bootstrap_servers = string
    controller_source_pvc   = string
    controller_cache_pvc    = string
    scanner_source_pvc      = string
    scanner_cache_pvc       = string
    scanner_cache_subpath   = string
    runtime_env             = string
    github = object({
      app_client_id          = optional(string, "")
      app_installation_id    = optional(string, "")
      app_private_key_secret = optional(string, "")
      token_secret           = optional(string, "")
    })
    request_interval_seconds  = optional(number, 5)
    schedule_interval_seconds = optional(number, 300)
    max_requests              = optional(number, 20)
    max_repositories          = optional(number, 5)
    cpu                       = optional(string, "2")
    memory                    = optional(string, "4Gi")
  })
  default  = null
  nullable = true

  validation {
    condition = var.code_security_worker == null ? true : (
      can(regex("^[0-9a-f]{40}$", var.code_security_worker.source_commit)) &&
      can(regex("^[a-z0-9.-]+(?::[0-9]+)?/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$", var.code_security_worker.image)) &&
      can(regex("^[a-z0-9.-]+(?::[0-9]+)?/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$", var.code_security_worker.scanner_job_image)) &&
      var.code_security_worker.scanner_job_image == var.code_security_worker.image &&
      can(regex("^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$", var.code_security_worker.scanner_namespace)) &&
      var.code_security_worker.scanner_namespace != var.namespace &&
      var.code_security_worker.scanner_namespace != "default" &&
      !startswith(var.code_security_worker.scanner_namespace, "kube-") &&
      trimspace(var.code_security_worker.identity_resource_id) != "" &&
      trimspace(var.code_security_worker.identity_client_id) != "" &&
      trimspace(var.code_security_worker.database_secret_name) != "" &&
      trimspace(var.code_security_worker.database_host) != "" &&
      var.code_security_worker.database_role == "fdai_code_security_worker" &&
      trimspace(var.code_security_worker.kafka_bootstrap_servers) != "" &&
      alltrue([
        for pvc in [
          var.code_security_worker.controller_source_pvc,
          var.code_security_worker.controller_cache_pvc,
          var.code_security_worker.scanner_source_pvc,
          var.code_security_worker.scanner_cache_pvc,
        ] : can(regex("^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$", pvc))
      ]) &&
      var.code_security_worker.controller_source_pvc != var.code_security_worker.controller_cache_pvc &&
      var.code_security_worker.scanner_source_pvc != var.code_security_worker.scanner_cache_pvc &&
      can(regex("^snapshots/[0-9a-f]{64}/cache$", var.code_security_worker.scanner_cache_subpath)) &&
      contains(["dev", "staging", "prod"], var.code_security_worker.runtime_env) &&
      var.code_security_worker.request_interval_seconds >= 1 &&
      var.code_security_worker.request_interval_seconds <= 60 &&
      var.code_security_worker.schedule_interval_seconds >= 60 &&
      var.code_security_worker.schedule_interval_seconds <= 86400 &&
      var.code_security_worker.max_requests >= 1 &&
      var.code_security_worker.max_requests <= 20 &&
      var.code_security_worker.max_repositories >= 1 &&
      var.code_security_worker.max_repositories <= 20 &&
      (
        (
          trimspace(var.code_security_worker.github.app_client_id) != "" &&
          trimspace(var.code_security_worker.github.app_installation_id) != "" &&
          trimspace(var.code_security_worker.github.app_private_key_secret) != "" &&
          trimspace(var.code_security_worker.github.token_secret) == ""
          ) || (
          trimspace(var.code_security_worker.github.app_client_id) == "" &&
          trimspace(var.code_security_worker.github.app_installation_id) == "" &&
          trimspace(var.code_security_worker.github.app_private_key_secret) == "" &&
          trimspace(var.code_security_worker.github.token_secret) != ""
        )
      )
    )
    error_message = "code_security_worker requires one digest-pinned controller/scanner image, a separate scanner namespace, restricted database role, broker, controller/scanner source and immutable cache PVC bindings, bounded settings, and exactly one complete GitHub binding."
  }
}

variable "identity_bridge" {
  description = "Optional compatibility bridge retained for images that require a managed-identity endpoint."
  type = object({
    config_map_name          = string
    script                   = string
    runtime_state_size_limit = optional(string, "256Mi")
  })
  default = null

  validation {
    condition = var.identity_bridge == null ? true : (
      can(regex("^[a-z0-9]([-a-z0-9]*[a-z0-9])?$", var.identity_bridge.config_map_name)) &&
      length(var.identity_bridge.script) > 0 &&
      length(var.identity_bridge.script) <= 65536 &&
      can(regex("^[1-9][0-9]*(Mi|Gi)$", var.identity_bridge.runtime_state_size_limit))
    )
    error_message = "The identity bridge requires a valid ConfigMap name, bounded script, and Mi or Gi runtime-state limit."
  }
}

variable "scheduled_jobs" {
  description = "Runtime-neutral scheduled job specifications."
  type = map(object({
    component               = string
    image                   = string
    identity_resource_id    = string
    identity_client_id      = string
    command                 = list(string)
    args                    = optional(list(string), [])
    schedule                = string
    suspend                 = optional(bool, false)
    deadline_seconds        = number
    retry_limit             = number
    cpu                     = string
    memory                  = string
    environment             = map(string)
    secret_environment      = optional(map(string), {})
    field_environment       = optional(map(string), {})
    identity_bridge_enabled = optional(bool, false)
  }))
  default = {}

  validation {
    condition = alltrue([
      for job in values(var.scheduled_jobs) :
      length(job.field_environment) == 0 || (
        job.component == "canary" &&
        job.field_environment == tomap({
          FDAI_CANARY_JOB_UID = "metadata.labels['batch.kubernetes.io/controller-uid']"
        }) &&
        !contains(keys(job.environment), "FDAI_CANARY_JOB_UID") &&
        !contains(keys(job.secret_environment), "FDAI_CANARY_JOB_UID")
      )
    ])
    error_message = "Field environment supports only the canary controller Job UID without duplicate bindings."
  }
}

variable "tags" {
  description = "Stable labels projected from deployment ownership tags."
  type        = map(string)
  default     = {}
}
