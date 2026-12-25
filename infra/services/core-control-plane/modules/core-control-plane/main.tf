locals {
  teams_notification_enabled      = var.teams_notification_binding.enabled
  teams_notification_endpoint_env = "FDAI_TEAMS_NOTIFICATION_ENDPOINT"
  stewardship_gitops_enabled      = var.stewardship_gitops.enabled
  stewardship_gitops_app_enabled  = local.stewardship_gitops_enabled && var.stewardship_gitops.auth_mode == "github_app"
  stewardship_gitops_token_enabled = (
    local.stewardship_gitops_enabled && var.stewardship_gitops.auth_mode == "static_token"
  )
  license_enabled = trimspace(var.license.token_secret_id) != ""
  mandatory_monitoring_webhook_secret_enabled = (
    var.mandatory_monitoring.enabled && trimspace(var.mandatory_monitoring.webhook_token_secret_id) != ""
  )
  # The key only makes handle encryption possible; the conversation.result_handles.enabled
  # runtime setting alone decides whether follow-up questions use it.
  result_handles_enabled = trimspace(var.result_handles.key_secret_id) != ""
  teams_notification_bindings_json = jsonencode({
    (var.teams_notification_binding.channel_id) = {
      kind         = "teams_workflow"
      enabled      = true
      trust_tiers  = var.teams_notification_binding.trust_tiers
      auth_mode    = "anyone"
      endpoint_env = "FDAI_TEAMS_NOTIFICATION_ENDPOINT"
    }
  })
  github_workflow_tools_enforce = local.stewardship_gitops_enabled && var.stewardship_gitops.workflow_tools_enforce
}

module "container_app" {
  source = "../../../_modules/container-app"

  name     = var.name
  platform = var.platform
  image    = var.image
  identity_ids = distinct(concat(
    [var.identity.resource_id],
    var.identity.extra_resource_ids,
    var.rca_reader_identity.resource_id == "" ? [] : [var.rca_reader_identity.resource_id],
    var.teams_approval_destination.identity_resource_id == "" ? [] : [var.teams_approval_destination.identity_resource_id],
  ))
  registry_identity_id = var.identity.resource_id
  command              = ["fdai-core-control-plane"]
  args                 = []
  secrets = concat([{
    name                = "database-dsn"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.database.dsn_secret_id
    }], trimspace(var.operator_request_receipts.core_signing_seed_secret_id) == "" ? [] : [{
    name                = "operator-request-core-signing-seed"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.operator_request_receipts.core_signing_seed_secret_id
    }], trimspace(var.operator_request_receipts.operator_signing_seed_secret_id) == "" ? [] : [{
    name                = "operator-request-operator-signing-seed"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.operator_request_receipts.operator_signing_seed_secret_id
    }], var.observation_context.enabled ? [{
    name                = "ohl-observation-signing-seed"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.observation_context.signing_seed_secret_id
    }] : [], var.governed_rca.enabled ? [{
    name                = "governed-rca-document-dsn"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.governed_rca.document_dsn_secret_id
    }] : [], local.teams_notification_enabled ? [{
    name                = "teams-notification-endpoint"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.teams_notification_binding.endpoint_secret_id
    }] : [], local.stewardship_gitops_token_enabled ? [{
    name                = "stewardship-gitops-token"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.stewardship_gitops.token_secret_id
    }] : [], local.stewardship_gitops_app_enabled ? [{
    name                = "stewardship-github-app-private-key"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.stewardship_gitops.app_private_key_secret_id
    }] : [], local.result_handles_enabled ? [{
    name                = "result-handle-material"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.result_handles.key_secret_id
    }] : [], local.license_enabled ? [{
    name                = "capability-license-token"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.license.token_secret_id
    }] : [], local.mandatory_monitoring_webhook_secret_enabled ? [{
    name                = "mandatory-monitoring-webhook-token"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.mandatory_monitoring.webhook_token_secret_id
  }] : [])
  environment = concat([
    { name = "FDAI_STATE_STORE_DSN", secret_name = "database-dsn" },
    { name = "POSTGRES_HOST", value = var.database.host },
    { name = "FDAI_DATABASE_ROLE", value = var.database.role },
    { name = "PGOPTIONS", value = "-c role=${var.database.role}" },
    { name = "FDAI_EXECUTION_VENUE", value = "deployed" },
    { name = "RUNTIME_ENV", value = var.runtime_env },
    { name = "FDAI_SOURCE_REVISION", value = var.source_revision },
    { name = "FDAI_STEWARDSHIP_AUDIT_INTERVAL_SECONDS", value = tostring(var.stewardship_audit_interval_seconds) },
    { name = "FDAI_HANDOVER_KNOWLEDGE_INTERVAL_SECONDS", value = tostring(var.handover_knowledge_interval_seconds) },
    { name = "AZURE_TENANT_ID", value = var.bootstrap.azure_tenant_id },
    { name = "AZURE_SUBSCRIPTION_ID", value = var.bootstrap.azure_subscription_id },
    { name = "AZURE_REGION", value = var.bootstrap.azure_region },
    { name = "POSTGRES_DATABASE", value = var.bootstrap.postgres_database },
    { name = "FDAI_MI_CLIENT_ID", value = var.identity.client_id },
    { name = "LLM_MODE", value = "azure" },
    { name = "LLM_RESOLVED_MODELS_PATH", value = "/app/resolved-models.json" },
    { name = "FDAI_LLM_ENDPOINT", value = trimspace(var.llm.endpoint) },
    { name = "FDAI_WEB_SEARCH_ENABLED", value = tostring(var.llm.web_search_enabled) },
    { name = "FDAI_WEB_SEARCH_ALLOWED_DOMAINS", value = join(",", var.llm.web_search_allowed_domains) },
    { name = "FDAI_WEB_SEARCH_MAX_RESULTS", value = tostring(var.llm.web_search_max_results) },
    { name = "FDAI_WEB_SEARCH_TIMEOUT_SECONDS", value = tostring(var.llm.web_search_timeout_seconds) },
    { name = "KAFKA_BOOTSTRAP_SERVERS", value = var.platform.kafka_bootstrap_servers },
    { name = "KAFKA_TOPIC_EVENTS", value = var.event_topics.events },
    { name = "FDAI_AUXILIARY_KAFKA_BOOTSTRAP_SERVERS", value = var.platform.operational_kafka_bootstrap_servers },
    { name = "FDAI_CANARY_TOPIC", value = var.event_topics.canary },
    { name = "FDAI_INVENTORY_RAW_TOPIC", value = var.event_topics.inventory_raw },
    { name = "FDAI_STARTUP_KAFKA_PROBE_TOPIC", value = var.event_topics.startup_probe },
    { name = "FDAI_STARTUP_KAFKA_SETTLE_SECONDS", value = tostring(var.startup_readiness.kafka_settle_seconds) },
    { name = "FDAI_STARTUP_PROBE_TIMEOUT_SECONDS", value = tostring(var.startup_readiness.probe_timeout_seconds) },
    { name = "FDAI_STARTUP_PHASE_TIMEOUT_SECONDS", value = tostring(var.startup_readiness.phase_timeout_seconds) },
    { name = "FDAI_EXECUTOR_COMMAND_TOPIC", value = var.event_topics.executor_command },
    { name = "FDAI_EXECUTOR_RECEIPT_TOPIC", value = var.event_topics.executor_receipt },
    { name = "FDAI_HIL_DECISION_TOPIC", value = var.event_topics.hil_decisions },
    { name = "FDAI_NOTIFICATION_RECEIPT_TOPIC", value = var.event_topics.notification_receipts },
    { name = "FDAI_STAGE_TOPIC", value = var.event_topics.pipeline_stages },
    { name = "FDAI_SEMANTIC_TURN_REQUEST_TOPIC", value = var.event_topics.semantic_requests },
    { name = "FDAI_SEMANTIC_TURN_PROJECTION_TOPIC", value = var.event_topics.semantic_projections },
    { name = "FDAI_SEMANTIC_TURN_PHYSICAL_TOPIC", value = var.event_topics.semantic_physical },
    { name = "FDAI_OPERATING_MODEL_TOPIC", value = var.event_topics.operating_model },
    { name = "FDAI_READ_INVESTIGATION_REQUEST_TOPIC", value = var.event_topics.read_investigation_requests },
    { name = "FDAI_INCIDENT_INTERVENTION_REQUEST_TOPIC", value = var.event_topics.incident_intervention_requests },
    { name = "FDAI_WORKFLOW_RECOVERY_OBSERVER_IDENTITIES", value = "observer:heimdall:azure-container-apps" },
    { name = "FDAI_START_CONSUMER", value = "1" },
    { name = "FDAI_HEALTH_PORT", value = tostring(var.health.port) },
    ], local.result_handles_enabled ? [
    { name = "FDAI_RESULT_HANDLE_MATERIAL", secret_name = "result-handle-material" },
    ] : [], trimspace(var.approval_profile_json) == "" ? [] : [
    { name = "FDAI_APPROVAL_PROFILE_JSON", value = var.approval_profile_json },
    ], trimspace(var.development_authority_profile_json) == "" ? [] : [
    { name = "FDAI_FULL_AUTHORITY_DEVELOPMENT_PROFILE_JSON", value = var.development_authority_profile_json },
    { name = "FDAI_FULL_AUTHORITY_DEVELOPMENT_EXECUTOR_PRINCIPAL", value = var.development_authority_executor_principal },
    ], (trimspace(var.operator_request_receipts.core_signing_seed_secret_id) == "" || trimspace(var.operator_request_receipts.operator_signing_seed_secret_id) == "") ? [] : [
    { name = "FDAI_OPERATOR_REQUEST_CORE_SIGNING_SEED", secret_name = "operator-request-core-signing-seed" },
    { name = "FDAI_OPERATOR_REQUEST_OPERATOR_TRUST_SEED", secret_name = "operator-request-operator-signing-seed" },
    { name = "FDAI_OPERATOR_REQUEST_CORE_PRODUCER_ID", value = var.operator_request_receipts.core_producer_id },
    { name = "FDAI_OPERATOR_REQUEST_OPERATOR_PRODUCER_ID", value = var.operator_request_receipts.operator_producer_id },
    ], trimspace(var.runtime_call_evidence.caller_resource_id) == "" ? [] : [
    { name = "FDAI_RUNTIME_CALL_CALLER_RESOURCE_ID", value = var.runtime_call_evidence.caller_resource_id },
    { name = "FDAI_RUNTIME_CALL_TARGET_RESOURCE_ID", value = var.runtime_call_evidence.target_resource_id },
    ], !local.license_enabled ? [] : [
    { name = "FDAI_LICENSE_TOKEN", secret_name = "capability-license-token" },
    { name = "FDAI_LICENSE_IMAGE_DIGEST", value = var.license.image_digest },
    { name = "FDAI_LICENSE_DEPLOYMENT_BINDING", value = var.license.deployment_digest },
    { name = "FDAI_LICENSE_TOKEN_REVISION", value = var.license.token_revision },
    ], trimspace(var.catalog_freshness.metadata_url) == "" ? [] : [
    { name = "FDAI_CATALOG_FRESHNESS_METADATA_URL", value = trimspace(var.catalog_freshness.metadata_url) },
    { name = "FDAI_CATALOG_FRESHNESS_ROOT_KEY_IDS", value = join(",", var.catalog_freshness.root_key_ids) },
    { name = "FDAI_CATALOG_FRESHNESS_ROOT_THRESHOLD", value = tostring(var.catalog_freshness.root_threshold > 0 ? var.catalog_freshness.root_threshold : length(var.catalog_freshness.root_key_ids)) },
    { name = "FDAI_CATALOG_FRESHNESS_REFRESH_SECONDS", value = tostring(var.catalog_freshness.refresh_seconds) },
    ], trimspace(var.decision_evidence_container_url) == "" ? [] : [
    { name = "FDAI_DECISION_EVIDENCE_CONTAINER_URL", value = trimspace(var.decision_evidence_container_url) },
    ], var.rca_reader_identity.client_id == "" ? [] : [
    { name = "FDAI_RCA_AZURE_READER_CLIENT_ID", value = var.rca_reader_identity.client_id },
    ], !local.teams_notification_enabled ? [] : [
    # A2/A4 delivery activates only through this explicit binding. Saving or
    # testing an endpoint in the Console never reaches this input, and the
    # runtime refuses the seeded placeholder value.
    { name = "FDAI_NOTIFICATION_BINDINGS_JSON", value = local.teams_notification_bindings_json },
    { name = local.teams_notification_endpoint_env, secret_name = "teams-notification-endpoint" },
    ], !local.stewardship_gitops_enabled ? [] : [
    { name = "FDAI_STEWARDSHIP_GOVERNANCE_ENABLED", value = "true" },
    ], var.stewardship_gitops.auth_mode == "console" ? [] : [
    { name = "FDAI_GITOPS_OWNER", value = var.stewardship_gitops.owner },
    { name = "FDAI_GITOPS_REPO", value = var.stewardship_gitops.repo },
    { name = "FDAI_GITHUB_WORKFLOW_TOOLS_ENFORCE", value = local.github_workflow_tools_enforce ? "1" : "0" },
    ], local.stewardship_gitops_token_enabled ? [
    { name = "FDAI_GITOPS_TOKEN", secret_name = "stewardship-gitops-token" },
    ] : local.stewardship_gitops_app_enabled ? [
    { name = "FDAI_GITHUB_APP_CLIENT_ID", value = var.stewardship_gitops.app_client_id },
    { name = "FDAI_GITHUB_APP_INSTALLATION_ID", value = var.stewardship_gitops.app_installation_id },
    { name = "FDAI_GITHUB_APP_PRIVATE_KEY", secret_name = "stewardship-github-app-private-key" },
    ] : [], var.teams_approval_destination.team_id == "" ? [] : [
    { name = "FDAI_TEAMS_APPROVAL_TEAM_ID", value = var.teams_approval_destination.team_id },
    { name = "FDAI_TEAMS_APPROVAL_CHANNEL_ID", value = var.teams_approval_destination.channel_id },
    { name = "FDAI_TEAMS_APPROVAL_ACTIVITY_URL", value = var.teams_approval_destination.activity_url },
    { name = "FDAI_TEAMS_BOT_MI_CLIENT_ID", value = var.teams_approval_destination.identity_client_id },
    ], !var.observation_context.enabled ? [] : [
    { name = "FDAI_OHL_OBSERVATION_SIGNING_SEED", secret_name = "ohl-observation-signing-seed" },
    { name = "FDAI_OHL_OBSERVER_IDENTITY", value = "observer:heimdall:azure-container-apps" },
    { name = "FDAI_OHL_OBSERVER_CREDENTIAL_LINEAGE", value = "azure-managed-identity:${var.identity.client_id}" },
    { name = "FDAI_OHL_EXECUTOR_CREDENTIAL_LINEAGE", value = var.observation_context.executor_credential_lineage },
    { name = "FDAI_OHL_VM_START_EXECUTOR_CREDENTIAL_LINEAGE", value = var.observation_context.vm_start_executor_credential_lineage },
    { name = "FDAI_OHL_SOURCE_IDENTITY", value = "source:promoted-azure-inventory" },
    { name = "FDAI_OHL_SOURCE_CREDENTIAL_LINEAGE", value = var.observation_context.source_credential_lineage },
    { name = "FDAI_OHL_SOURCE_MI_CLIENT_ID", value = var.observation_context.source_identity_client_id },
    { name = "FDAI_OHL_VERIFIER_IDENTITY", value = "observation-verifier:ohl-ed25519" },
    ], !var.governed_rca.enabled ? [] : [
    { name = "FDAI_RCA_DOCUMENT_DSN", secret_name = "governed-rca-document-dsn" },
    { name = "FDAI_RCA_GOVERNED_COLLECTION_ID", value = var.governed_rca.collection_id },
    { name = "FDAI_RCA_GOVERNED_ACCESS_REFS_JSON", value = jsonencode(var.governed_rca.allowed_access_refs) },
    { name = "FDAI_RCA_GOVERNED_ACTOR_GROUPS_JSON", value = jsonencode(var.governed_rca.actor_groups) },
    { name = "FDAI_RCA_DOCUMENT_FRESHNESS_SECONDS", value = tostring(var.governed_rca.freshness_ceiling_seconds) },
    ], length(var.llm.model_endpoints) == 0 ? [] : [
    { name = "FDAI_MODEL_ENDPOINTS_JSON", value = jsonencode(var.llm.model_endpoints) },
    ], var.llm.resolved_models_digest == "" ? [] : [
    { name = "LLM_RESOLVED_MODELS_SHA256", value = var.llm.resolved_models_digest },
    ], !nonsensitive(var.configuration_drift.enabled) ? [] : [
    { name = "FDAI_CONFIGURATION_DRIFT_ENABLED", value = "1" },
    { name = "FDAI_CONFIGURATION_BASELINE_URL", value = var.configuration_drift.baseline_url },
    { name = "FDAI_CONFIGURATION_BASELINE_VERSION", value = var.configuration_drift.baseline_version },
    { name = "FDAI_CONFIGURATION_BASELINE_SHA256", value = var.configuration_drift.baseline_sha256 },
    { name = "FDAI_CONFIGURATION_SCOPE", value = var.configuration_drift.scope },
    { name = "FDAI_CONFIGURATION_SUBSCRIPTIONS_JSON", value = jsonencode(var.configuration_drift.subscription_scopes) },
    { name = "FDAI_CONFIGURATION_ATTRIBUTE_PATHS_JSON", value = jsonencode(var.configuration_drift.attribute_paths) },
    { name = "FDAI_CONFIGURATION_ARG_ENDPOINT", value = var.configuration_drift.arg_endpoint },
    ], !var.diagnostic_ingest.enabled ? [] : [
    { name = "FDAI_DIAGNOSTIC_KAFKA_BOOTSTRAP_SERVERS", value = var.diagnostic_ingest.bootstrap_servers },
    { name = "FDAI_DIAGNOSTIC_TOPIC", value = var.diagnostic_ingest.topic },
    { name = "FDAI_DIAGNOSTIC_METRIC_WHITELIST_JSON", value = jsonencode(var.diagnostic_ingest.metric_whitelist) },
    { name = "FDAI_DIAGNOSTIC_CONSUMER_GROUP_ID", value = var.diagnostic_ingest.consumer_group_id },
    ], !var.operating_intent_source.enabled ? [] : [
    { name = "FDAI_OPERATING_INTENT_SOURCE_PATH", value = var.operating_intent_source.path },
    { name = "FDAI_OPERATING_INTENT_SOURCE_REVISION", value = var.operating_intent_source.revision },
    { name = "FDAI_OPERATING_INTENT_SOURCE_SHA256", value = var.operating_intent_source.sha256 },
    { name = "FDAI_OPERATING_INTENT_SOURCE_GENERATION", value = tostring(var.operating_intent_source.generation) },
    ], (!var.operating_intent_source.enabled
    || trimspace(var.operating_intent_source.expected_counts_json) == "") ? [] : [
    { name = "FDAI_OPERATING_INTENT_SOURCE_EXPECTED_COUNTS_JSON", value = var.operating_intent_source.expected_counts_json },
    ], (!var.operating_intent_source.enabled
    || var.operating_intent_source.revalidate_seconds == 0) ? [] : [
    { name = "FDAI_OPERATING_INTENT_SOURCE_REVALIDATE_SECONDS", value = tostring(var.operating_intent_source.revalidate_seconds) },
    ], !var.service_health_signals_enabled ? [] : [
    { name = "FDAI_SERVICE_HEALTH_SIGNALS_ENABLED", value = "1" },
    ], !var.mandatory_monitoring.enabled ? [] : [
    { name = "FDAI_MANDATORY_MONITORING_ENABLED", value = "true" },
    { name = "FDAI_MANDATORY_SCHEDULER_ENABLED", value = var.mandatory_monitoring.scheduler_enabled ? "true" : "false" },
    { name = "FDAI_MANDATORY_KUDU_PROBE_ENABLED", value = var.mandatory_monitoring.kudu_probe_enabled ? "true" : "false" },
    { name = "FDAI_MANDATORY_KUDU_INTERVAL_SECS", value = tostring(var.mandatory_monitoring.kudu_interval_secs) },
    ], (!var.mandatory_monitoring.enabled
    || trimspace(var.mandatory_monitoring.policy_json) == "") ? [] : [
    { name = "FDAI_MANDATORY_POLICY_JSON", value = var.mandatory_monitoring.policy_json },
    ], (!var.mandatory_monitoring.enabled
    || length(var.mandatory_monitoring.workspace_ids) == 0) ? [] : [
    { name = "FDAI_MANDATORY_WORKSPACE_IDS", value = join(",", var.mandatory_monitoring.workspace_ids) },
    { name = "FDAI_MANDATORY_LA_GROUP_SIZE", value = tostring(var.mandatory_monitoring.la_group_size) },
    ], (!var.mandatory_monitoring.enabled
    || trimspace(var.mandatory_monitoring.alert_eventhub_bootstrap) == "") ? [] : [
    { name = "FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP", value = var.mandatory_monitoring.alert_eventhub_bootstrap },
    { name = "FDAI_MANDATORY_ALERT_EVENTHUB_TOPIC", value = var.mandatory_monitoring.alert_eventhub_topic },
    ], !local.mandatory_monitoring_webhook_secret_enabled ? [] : [
    { name = "FDAI_MANDATORY_WEBHOOK_TOKEN", secret_name = "mandatory-monitoring-webhook-token" },
  ])
  health            = var.health
  scaling           = var.scaling
  component         = "core-control-plane"
  rollback_strategy = var.rollback.strategy
  tags              = var.tags
}
