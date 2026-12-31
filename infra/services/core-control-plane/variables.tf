# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "name" {
  description = "Core control-plane Container App name."
  type        = string
}

variable "platform" {
  description = "Shared platform outputs supplied by the platform state owner."
  type = object({
    resource_group_name                 = string
    container_app_environment_id        = string
    acr_login_server                    = string
    kafka_bootstrap_servers             = string
    operational_kafka_bootstrap_servers = optional(string, "")
  })
}

variable "decision_evidence_container_url" {
  description = "Optional private Blob container that retains governed decision-evidence admissions."
  type        = string
  default     = ""

  validation {
    condition = (
      trimspace(var.decision_evidence_container_url) == "" ||
      can(regex("^https://[^/]+/[^/]+$", trimspace(var.decision_evidence_container_url)))
    )
    error_message = "decision_evidence_container_url must be empty or one HTTPS Blob container URL."
  }
}

variable "approval_profile_json" {
  description = "Not supported. No service reads this approval setting, so it must stay empty."
  type        = string
  default     = ""
  sensitive   = true

  validation {
    condition     = trimspace(var.approval_profile_json) == ""
    error_message = "approval_profile_json has no effect, because no service reads it. Every real change needs another person. Leave it empty."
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

variable "image" {
  description = "Promoted Core OCI image. Pin by digest for protected environments."
  type        = string
}

variable "source_revision" {
  description = "Exact source commit represented by the promoted Core image."
  type        = string

  validation {
    condition     = can(regex("^[0-9a-f]{40}([0-9a-f]{24})?$", var.source_revision))
    error_message = "source_revision must be a full lowercase Git SHA-1 or SHA-256."
  }
}

variable "bootstrap" {
  description = "Required provider and PostgreSQL coordinates consumed by the Core bootstrap."
  type = object({
    azure_tenant_id       = string
    azure_subscription_id = string
    azure_region          = string
    postgres_host         = string
    postgres_database     = string
  })
}

variable "identity" {
  description = "Service-owned workload identity outputs supplied by the identity state owner."
  type = object({
    resource_id        = string
    client_id          = string
    extra_resource_ids = optional(list(string), [])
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
  description = "Seed secret references and producer ids for authenticated raw operator_request ingress."
  type = object({
    core_signing_seed_secret_id     = optional(string, "")
    operator_signing_seed_secret_id = optional(string, "")
    core_producer_id                = optional(string, "core-control-plane")
    operator_producer_id            = optional(string, "operator-service")
  })
  default = {}
}

variable "result_handles" {
  description = "Key Vault secret reference for the AES-256-GCM key that encrypts stored result handles. Empty = no handle key; follow-up questions stay off."
  type = object({
    key_secret_id = optional(string, "")
  })
  default = {}
}

variable "rca_reader_identity" {
  description = "Optional read-only Azure identity for Activity Log-backed T1 RCA."
  type = object({
    resource_id = optional(string, "")
    client_id   = optional(string, "")
  })
  default = {}

  validation {
    condition = (
      (trimspace(var.rca_reader_identity.resource_id) == "") ==
      (trimspace(var.rca_reader_identity.client_id) == "")
    )
    error_message = "rca_reader_identity resource_id and client_id must be configured together."
  }
}

variable "event_topics" {
  description = "Event Hub entity names owned by the shared event-bus state."
  type = object({
    canary                         = optional(string, "fdai.control.canary")
    events                         = string
    executor_command               = string
    executor_receipt               = string
    hil_decisions                  = optional(string, "fdai.hil.decisions")
    inventory_raw                  = optional(string, "fdai.inventory.raw")
    pipeline_stages                = optional(string, "fdai.pipeline.stages")
    startup_probe                  = optional(string, "runtime.startup.probe")
    semantic_requests              = optional(string, "operator.semantic-turn.requests")
    semantic_projections           = optional(string, "core.semantic-turn.projections")
    semantic_physical              = optional(string, "fdai.pantheon.objects")
    operating_model                = optional(string, "fdai.operating-model")
    read_investigation_requests    = optional(string, "operator.read-investigation.requests")
    incident_intervention_requests = optional(string, "operator.incident-intervention.requests")
    notification_receipts          = optional(string, "fdai.notifications.delivery-receipts")
  })
}

variable "teams_notification_binding" {
  description = "Explicit A2/A4 Teams Workflows activation. Saving an endpoint never activates delivery; this input does."
  type = object({
    enabled            = optional(bool, false)
    channel_id         = optional(string, "teams-ops")
    trust_tiers        = optional(list(string), ["a2_operational_alert"])
    endpoint_secret_id = optional(string, "")
  })
  default = {}
  validation {
    condition = !var.teams_notification_binding.enabled || (
      trimspace(var.teams_notification_binding.channel_id) != "" &&
      trimspace(var.teams_notification_binding.endpoint_secret_id) != "" &&
      length(var.teams_notification_binding.trust_tiers) > 0
    )
    error_message = "An activated Teams notification binding requires a channel id, an endpoint secret id, and at least one trust tier."
  }
  validation {
    condition = length(setsubtract(
      toset(var.teams_notification_binding.trust_tiers),
      toset(["a2_operational_alert", "a4_digest"]),
    )) == 0
    error_message = "A Teams Workflows notification binding may only carry a2_operational_alert or a4_digest; A1 approvals require the authenticated Bot path."
  }
}

variable "teams_approval_destination" {
  description = "Optional group-connected Teams destination and Bot activity endpoint for A1."
  type = object({
    team_id              = string
    channel_id           = string
    activity_url         = string
    identity_resource_id = string
    identity_client_id   = string
  })
  default = {
    team_id              = ""
    channel_id           = ""
    activity_url         = ""
    identity_resource_id = ""
    identity_client_id   = ""
  }
  validation {
    condition = length(compact([
      var.teams_approval_destination.team_id,
      var.teams_approval_destination.channel_id,
      var.teams_approval_destination.activity_url,
      var.teams_approval_destination.identity_resource_id,
      var.teams_approval_destination.identity_client_id,
      ])) == 0 || (
      length(compact([
        var.teams_approval_destination.team_id,
        var.teams_approval_destination.channel_id,
        var.teams_approval_destination.activity_url,
        var.teams_approval_destination.identity_resource_id,
        var.teams_approval_destination.identity_client_id,
      ])) == 5 &&
      startswith(var.teams_approval_destination.activity_url, "https://") &&
      startswith(var.teams_approval_destination.identity_resource_id, "/subscriptions/")
    )
    error_message = "Teams approval team_id, channel_id, HTTPS activity_url, identity_resource_id, and identity_client_id must be configured together."
  }
}

variable "stewardship_gitops" {
  description = "Platform-owned Key Vault reference and target for review-only stewardship PRs."
  type = object({
    enabled                   = optional(bool, false)
    owner                     = optional(string, "")
    workflow_tools_enforce    = optional(bool, false)
    repo                      = optional(string, "")
    auth_mode                 = optional(string, "")
    token_secret_id           = optional(string, "")
    app_client_id             = optional(string, "")
    app_installation_id       = optional(string, "")
    app_private_key_secret_id = optional(string, "")
    webhook_secret_id         = optional(string, "")
  })
  default   = {}
  sensitive = true

  validation {
    condition = !var.stewardship_gitops.enabled || (
      var.stewardship_gitops.auth_mode == "console" &&
      trimspace(var.stewardship_gitops.owner) == "" &&
      trimspace(var.stewardship_gitops.repo) == "" &&
      trimspace(var.stewardship_gitops.token_secret_id) == "" &&
      trimspace(var.stewardship_gitops.app_private_key_secret_id) == "" &&
      trimspace(var.stewardship_gitops.webhook_secret_id) == ""
      ) || (
      trimspace(var.stewardship_gitops.owner) != "" &&
      trimspace(var.stewardship_gitops.repo) != "" &&
      (
        (
          var.stewardship_gitops.auth_mode == "static_token" &&
          trimspace(var.stewardship_gitops.token_secret_id) != "" &&
          trimspace(var.stewardship_gitops.app_private_key_secret_id) == ""
        ) ||
        (
          var.stewardship_gitops.auth_mode == "github_app" &&
          trimspace(var.stewardship_gitops.token_secret_id) == "" &&
          trimspace(var.stewardship_gitops.app_client_id) != "" &&
          can(regex("^[1-9][0-9]*$", var.stewardship_gitops.app_installation_id)) &&
          trimspace(var.stewardship_gitops.app_private_key_secret_id) != ""
        )
      )
    )
    error_message = "Enabled stewardship delivery requires either Console-governed mode with no Git host inputs, or owner, repo, and exactly one static-token or GitHub App credential binding."
  }
  validation {
    condition     = !var.stewardship_gitops.workflow_tools_enforce || var.stewardship_gitops.enabled
    error_message = "Workflow tool enforcement requires stewardship GitOps to be enabled."
  }
}

variable "database" {
  description = "Role-scoped database secret reference supplied by the state-store state owner."
  type = object({
    dsn_secret_id = string
    host          = string
    role          = string
  })
  sensitive = true
  validation {
    condition     = trimspace(var.database.host) != ""
    error_message = "database.host must contain the non-secret PostgreSQL endpoint identity."
  }
}

variable "catalog_freshness" {
  description = "Optional installation-side freshness of the Release Hub's signed catalog metadata. When set, the Core verifies the public metadata against the pinned root key ids and returns operator-override promotions to shadow mode while it is expired or unverified. It only lowers authority."
  type = object({
    metadata_url    = optional(string, "")
    root_key_ids    = optional(list(string), [])
    root_threshold  = optional(number, 0)
    refresh_seconds = optional(number, 300)
  })
  default = {}

  validation {
    condition = trimspace(var.catalog_freshness.metadata_url) == "" || (
      can(regex("^https://[^/@\\s]+(/[^#\\s]*)?$", trimspace(var.catalog_freshness.metadata_url))) &&
      length(var.catalog_freshness.root_key_ids) > 0 &&
      alltrue([for id in var.catalog_freshness.root_key_ids : can(regex("^ed25519-[0-9a-f]{64}$", id))]) &&
      length(distinct(var.catalog_freshness.root_key_ids)) == length(var.catalog_freshness.root_key_ids) &&
      var.catalog_freshness.root_threshold >= 0 &&
      var.catalog_freshness.root_threshold <= length(var.catalog_freshness.root_key_ids) &&
      var.catalog_freshness.refresh_seconds >= 30
    )
    error_message = "A catalog freshness selection needs an https metadata URL without credentials, unique ed25519 root key ids, a threshold no larger than the pin, and a refresh of at least 30 seconds."
  }
  validation {
    condition     = trimspace(var.catalog_freshness.metadata_url) != "" || length(var.catalog_freshness.root_key_ids) == 0
    error_message = "Root key ids without a metadata URL select nothing; set both or neither."
  }
}

variable "license" {
  description = "Optional versionless Key Vault reference and non-secret bindings for a signed capability license."
  type = object({
    token_secret_id   = optional(string, "")
    image_digest      = optional(string, "")
    deployment_digest = optional(string, "")
    token_revision    = optional(string, "")
  })
  default = {}

  validation {
    condition = (
      trimspace(var.license.token_secret_id) == "" &&
      trimspace(var.license.image_digest) == "" &&
      trimspace(var.license.deployment_digest) == "" &&
      trimspace(var.license.token_revision) == ""
      ) || (
      can(regex("^https://[^/]+/secrets/[^/]+$", trimspace(var.license.token_secret_id))) &&
      can(regex("^[0-9a-f]{64}$", trimspace(var.license.image_digest))) &&
      can(regex("^[0-9a-f]{64}$", trimspace(var.license.deployment_digest))) &&
      can(regex("^[0-9a-f]{64}$", trimspace(var.license.token_revision)))
    )
    error_message = "license must be empty or contain one versionless HTTPS Key Vault secret id and three lowercase SHA-256 digests."
  }
}

variable "health" {
  description = "Internal health probe contract."
  type = object({
    port                    = number
    liveness_path           = string
    readiness_path          = string
    startup_path            = optional(string)
    interval_seconds        = optional(number, 30)
    timeout_seconds         = optional(number, 3)
    failure_count_threshold = optional(number, 3)
    startup_failure_count   = optional(number, 30)
  })
  default = {
    port           = 8080
    liveness_path  = "/live"
    readiness_path = "/ready"
    # The runtime opens this port only after startup readiness runs its four phases,
    # each bounded by phase_timeout_seconds, so the startup budget must exceed 4 x 75s.
    startup_path          = "/live"
    startup_failure_count = 90
  }
}

variable "rollback" {
  description = "Revision rollback contract consumed by the deployment orchestrator."
  type = object({
    strategy                 = string
    previous_image           = string
    max_unavailable_replicas = optional(number, 0)
  })

  validation {
    condition     = contains(["previous-revision", "image-redeploy"], var.rollback.strategy)
    error_message = "rollback.strategy must be previous-revision or image-redeploy."
  }
}

variable "runtime_env" {
  description = "Deployment environment, independent of authority and execution venue."
  type        = string

  validation {
    condition     = contains(["dev", "staging", "prod"], var.runtime_env)
    error_message = "runtime_env must be dev, staging, or prod."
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

variable "handover_knowledge_interval_seconds" {
  description = "Interval for restart-safe handover gap and candidate event production."
  type        = number
  default     = 60

  validation {
    condition     = var.handover_knowledge_interval_seconds >= 10
    error_message = "handover_knowledge_interval_seconds MUST be >= 10."
  }
}

variable "startup_readiness" {
  description = "Bounded Event Hubs consumer-settle and startup probe deadlines."
  type = object({
    kafka_settle_seconds  = number
    probe_timeout_seconds = number
    phase_timeout_seconds = number
  })
  default = {
    kafka_settle_seconds  = 12
    probe_timeout_seconds = 30
    phase_timeout_seconds = 75
  }

  validation {
    condition = (
      var.startup_readiness.kafka_settle_seconds >= 0 &&
      var.startup_readiness.probe_timeout_seconds > var.startup_readiness.kafka_settle_seconds &&
      var.startup_readiness.phase_timeout_seconds > var.startup_readiness.probe_timeout_seconds * 2
    )
    error_message = "startup_readiness requires non-negative settle time, a larger probe timeout, and phase headroom beyond both default retry attempts."
  }
}

variable "llm" {
  description = "Attested Core model endpoint and controlled external-information egress settings."
  type = object({
    endpoint                   = string
    model_endpoints            = optional(map(string), {})
    web_search_enabled         = optional(bool, false)
    web_search_allowed_domains = optional(list(string), [])
    web_search_max_results     = optional(number, 8)
    web_search_timeout_seconds = optional(number, 45)
    resolved_models_digest     = optional(string, "")
  })

  validation {
    condition = can(regex(
      "^https://[^/?#]+/?$",
      trimspace(var.llm.endpoint)
    ))
    error_message = "llm.endpoint must be an HTTPS origin without a path, query, or fragment."
  }

  validation {
    condition = (
      length(var.llm.model_endpoints) <= 16 &&
      alltrue([
        for reference, endpoint in var.llm.model_endpoints :
        (
          startswith(reference, "azure-openai:") &&
          can(regex(
            "^[a-z0-9][a-z0-9-]{0,62}[a-z0-9]$",
            trimprefix(reference, "azure-openai:")
          )) &&
          lower(trimsuffix(trimspace(endpoint), "/")) == "https://${trimprefix(reference, "azure-openai:")}.openai.azure.com"
          ) || (
          startswith(reference, "azure-foundry:") &&
          can(regex(
            "^[a-z0-9][a-z0-9-]{0,62}[a-z0-9]$",
            trimprefix(reference, "azure-foundry:")
          )) &&
          lower(trimsuffix(trimspace(endpoint), "/")) == "https://${trimprefix(reference, "azure-foundry:")}.services.ai.azure.com"
        )
      ])
    )
    error_message = "llm.model_endpoints must contain at most 16 exact account-qualified Azure OpenAI or Foundry HTTPS origins."
  }

  validation {
    condition = (
      length(var.llm.model_endpoints) == 0 ||
      contains(
        [for endpoint in values(var.llm.model_endpoints) : lower(trimsuffix(trimspace(endpoint), "/"))],
        lower(trimsuffix(trimspace(var.llm.endpoint), "/"))
      )
    )
    error_message = "llm.model_endpoints must include the primary llm.endpoint origin when provided."
  }

  validation {
    condition = (
      length(var.llm.web_search_allowed_domains) <= 100 &&
      alltrue([
        for domain in var.llm.web_search_allowed_domains :
        can(regex("^[A-Za-z0-9](?:[A-Za-z0-9.-]{0,251}[A-Za-z0-9])?$", domain))
      ]) &&
      (!var.llm.web_search_enabled || length(var.llm.web_search_allowed_domains) > 0) &&
      var.llm.web_search_max_results >= 1 &&
      var.llm.web_search_max_results <= 20 &&
      var.llm.web_search_timeout_seconds >= 0.1 &&
      var.llm.web_search_timeout_seconds <= 90
    )
    error_message = "Enabled web search requires 1-100 valid hosts, max_results in [1, 20], and timeout_seconds in [0.1, 90]."
  }

  validation {
    condition = (
      var.llm.resolved_models_digest == "" ||
      can(regex("^[0-9a-f]{64}$", var.llm.resolved_models_digest))
    )
    error_message = "llm.resolved_models_digest must be empty or a lowercase SHA-256 digest."
  }
}

variable "observation_context" {
  description = "Optional deployment-owned signed context for Heimdall executed-action observations."
  type = object({
    enabled                              = optional(bool, false)
    signing_seed_secret_id               = optional(string, "")
    executor_credential_lineage          = optional(string, "")
    vm_start_executor_credential_lineage = optional(string, "")
    source_credential_lineage            = optional(string, "")
    source_identity_client_id            = optional(string, "")
  })
  default = {}

  validation {
    condition = !var.observation_context.enabled || (
      can(regex("^https://[^/]+/secrets/[^/]+(/[^/]+)?$", var.observation_context.signing_seed_secret_id)) &&
      trimspace(var.observation_context.executor_credential_lineage) != "" &&
      trimspace(var.observation_context.vm_start_executor_credential_lineage) != "" &&
      trimspace(var.observation_context.source_credential_lineage) != "" &&
      can(regex("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$", lower(trimspace(var.observation_context.source_identity_client_id)))) &&
      length(distinct([
        lower(trimspace(var.observation_context.executor_credential_lineage)),
        lower(trimspace(var.observation_context.vm_start_executor_credential_lineage)),
        lower(trimspace(var.observation_context.source_credential_lineage)),
      ])) == 3
    )
    error_message = "Enabled observation_context requires a Key Vault secret id, source identity client id, and distinct scale-out executor, VM-start executor, and source credential lineages."
  }
}

variable "governed_rca" {
  description = "Optional principal-scoped governed document evidence for automated Incident RCA."
  type = object({
    enabled                   = optional(bool, false)
    document_dsn_secret_id    = optional(string, "")
    collection_id             = optional(string, "")
    allowed_access_refs       = optional(list(string), [])
    actor_groups              = optional(list(string), [])
    freshness_ceiling_seconds = optional(number, 86400)
  })
  default   = {}
  sensitive = true

  validation {
    condition = !var.governed_rca.enabled || (
      trimspace(var.governed_rca.document_dsn_secret_id) != "" &&
      trimspace(var.governed_rca.collection_id) != "" &&
      length(var.governed_rca.allowed_access_refs) >= 1 &&
      length(var.governed_rca.allowed_access_refs) <= 64 &&
      var.governed_rca.allowed_access_refs == sort(distinct(var.governed_rca.allowed_access_refs)) &&
      alltrue([for value in var.governed_rca.allowed_access_refs : trimspace(value) != ""]) &&
      length(var.governed_rca.actor_groups) >= 1 &&
      length(var.governed_rca.actor_groups) <= 64 &&
      var.governed_rca.actor_groups == sort(distinct(var.governed_rca.actor_groups)) &&
      alltrue([for value in var.governed_rca.actor_groups : trimspace(value) != ""]) &&
      var.governed_rca.freshness_ceiling_seconds >= 60 &&
      var.governed_rca.freshness_ceiling_seconds <= 604800 &&
      floor(var.governed_rca.freshness_ceiling_seconds) == var.governed_rca.freshness_ceiling_seconds
    )
    error_message = "Enabled governed_rca requires a read-only DSN secret, collection, 1-64 ordered unique access refs and groups, and a freshness ceiling in [60, 604800]."
  }
}

variable "configuration_drift" {
  description = "Optional scope-pinned read-only Azure Resource Graph configuration drift binding."
  type = object({
    enabled             = optional(bool, false)
    baseline_url        = optional(string, "")
    baseline_version    = optional(string, "")
    baseline_sha256     = optional(string, "")
    scope               = optional(string, "")
    subscription_scopes = optional(list(string), [])
    attribute_paths     = optional(list(string), [])
    arg_endpoint        = optional(string, "https://management.azure.com")
  })
  default   = {}
  sensitive = true
}

variable "diagnostic_ingest" {
  description = "Optional Azure diagnostic Event Hub Kafka ingestion binding."
  type = object({
    enabled           = optional(bool, false)
    bootstrap_servers = optional(string, "")
    topic             = optional(string, "")
    metric_whitelist  = optional(list(string), [])
    consumer_group_id = optional(string, "fdai-diagnostic-normalizer")
  })
  default = {}
}

variable "operating_intent_source" {
  description = "Deployment-owned six-type operating-intent source binding: image path, exact pinned revision, whole-document sha256 digest (provenance included), exact expected instance counts for ServiceObjective, RecoveryObjective, CostObjective, ArchitectureConstraint, Ownership, and ChangeWindow, the rollout generation that fences admission writes across a rolling deployment, and the bounded revalidation interval that keeps admission current after startup. The binding is on by default and pins the customer-agnostic generic source baked into the Core image at /app/config/operating-intent/generic-source.json. Every pinned value lives on its own optional attribute, so tuning one field (for example revalidate_seconds) keeps the shipped binding rather than silently disabling it; a deployment that owns a reviewed source overrides path, revision, sha256, expected_counts_json, and generation together."
  type = object({
    enabled              = optional(bool, true)
    path                 = optional(string, "/app/config/operating-intent/generic-source.json")
    revision             = optional(string, "operating-intent-source:generic@1.0.0")
    sha256               = optional(string, "sha256:a359ad5094e8fca59fb4a2144afdcf471d78c182df1cca1ecbb4e26596b89d6d")
    expected_counts_json = optional(string, "{\"ArchitectureConstraint\":1,\"ChangeWindow\":1,\"CostObjective\":1,\"Ownership\":1,\"RecoveryObjective\":1,\"ServiceObjective\":1}")
    generation           = optional(number, 1)
    revalidate_seconds   = optional(number, 0)
  })
  default = {}

  validation {
    condition = !var.operating_intent_source.enabled || (
      trimspace(var.operating_intent_source.path) != "" &&
      trimspace(var.operating_intent_source.revision) != "" &&
      can(regex("^sha256:[0-9a-f]{64}$", var.operating_intent_source.sha256))
    )
    error_message = "Enabled operating_intent_source requires a source path, an exact pinned revision, and a sha256: content digest."
  }

  validation {
    condition = (
      !var.operating_intent_source.enabled ||
      var.operating_intent_source.path == "/app/config/operating-intent/generic-source.json"
      ) || (
      var.operating_intent_source.revision != "operating-intent-source:generic@1.0.0" &&
      var.operating_intent_source.sha256 != "sha256:a359ad5094e8fca59fb4a2144afdcf471d78c182df1cca1ecbb4e26596b89d6d"
    )
    error_message = "An operating_intent_source that replaces the shipped generic path MUST also replace its pinned revision and sha256; a partial override would pin a document the deployment does not supply."
  }

  validation {
    condition = (
      var.operating_intent_source.generation == floor(var.operating_intent_source.generation) &&
      var.operating_intent_source.generation >= 1
    )
    error_message = "operating_intent_source.generation MUST be an integer of 1 or more; raise it whenever the pinned binding changes so a departing replica cannot overwrite the new rollout's admission."
  }
}

variable "scaling" {
  description = "Replica and resource limits for the Core service."
  type = object({
    min_replicas = number
    max_replicas = number
    cpu          = number
    memory       = string
  })
  default = {
    min_replicas = 1
    max_replicas = 3
    cpu          = 0.5
    memory       = "1Gi"
  }

  validation {
    condition     = var.scaling.min_replicas >= 1 && var.scaling.max_replicas >= var.scaling.min_replicas
    error_message = "Core requires at least one replica until a credential-free Kafka scaler is proven."
  }
}

variable "tags" {
  description = "Deployment-supplied generic resource tags."
  type        = map(string)
  default     = {}
}

variable "service_health_signals_enabled" {
  description = "Record Azure Service Health report signals from the observation campaign. Off by default; grants no Azure write or execution authority."
  type        = bool
  default     = false
}

variable "installation_role_proofs" {
  description = "Digests of the strong roles that the Terraform configurations of this installation gave: the installation_role_proofs outputs of infra, infra/bootstrap and infra/runtimes/aks/cluster together. Core uses them to tell these roles from any other role. An empty list keeps every alert."
  type        = list(string)
  default     = []

  validation {
    condition     = length(distinct(var.installation_role_proofs)) <= 100 && alltrue([for one in var.installation_role_proofs : can(regex("^[0-9a-f]{32}$", one))])
    error_message = "installation_role_proofs must hold at most 100 digests of 32 hexadecimal digits."
  }
}

variable "mandatory_monitoring" {
  description = "Optional FDAI mandatory security monitoring runtime binding for the HTTP core-control-plane service (P4-04)."
  type = object({
    enabled                 = optional(bool, false)
    scheduler_enabled       = optional(bool, true)
    kudu_probe_enabled      = optional(bool, false)
    kudu_interval_secs      = optional(number, 3600)
    policy_json             = optional(string, "")
    webhook_token_secret_id = optional(string, "")
    workspace_ids           = optional(list(string), [])
    la_group_size           = optional(number, 10)
    # Event Hub alert intake: host:9093 of the namespace and the hub name. Empty bootstrap = off.
    alert_eventhub_bootstrap = optional(string, "")
    alert_eventhub_topic     = optional(string, "mandatory-alerts")
  })
  default = {}

  validation {
    condition     = var.mandatory_monitoring.kudu_interval_secs >= 300 && var.mandatory_monitoring.kudu_interval_secs <= 604800 && floor(var.mandatory_monitoring.kudu_interval_secs) == var.mandatory_monitoring.kudu_interval_secs
    error_message = "mandatory_monitoring.kudu_interval_secs must be a whole number of seconds between 300 and 604800."
  }

  validation {
    condition = (
      length(var.mandatory_monitoring.workspace_ids) <= 65 &&
      alltrue([for id in var.mandatory_monitoring.workspace_ids : can(regex("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$", id))])
    )
    error_message = "mandatory_monitoring.workspace_ids must hold at most 65 Log Analytics workspace customer ids (GUIDs), primary first."
  }

  validation {
    condition     = var.mandatory_monitoring.la_group_size >= 1 && var.mandatory_monitoring.la_group_size <= 50 && floor(var.mandatory_monitoring.la_group_size) == var.mandatory_monitoring.la_group_size
    error_message = "mandatory_monitoring.la_group_size must be a whole number between 1 and 50."
  }

  validation {
    condition = var.mandatory_monitoring.alert_eventhub_bootstrap == "" || (
      can(regex("^[A-Za-z0-9.-]+:9093$", var.mandatory_monitoring.alert_eventhub_bootstrap)) &&
      trimspace(var.mandatory_monitoring.alert_eventhub_topic) != ""
    )
    error_message = "mandatory_monitoring.alert_eventhub_bootstrap must be empty or host:9093 with a non-empty alert_eventhub_topic."
  }
}
