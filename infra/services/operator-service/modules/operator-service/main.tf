# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

module "container_app" {
  source = "../../../_modules/container-app"

  name                 = var.name
  platform             = var.platform
  image                = var.image
  identity_ids         = [var.identity.runtime_resource_id, var.identity.command_resource_id]
  registry_identity_id = var.identity.runtime_resource_id
  command              = ["fdai-operator-service"]
  args                 = []
  secrets = concat([{
    name                = "database-dsn"
    identity            = var.identity.runtime_resource_id
    key_vault_secret_id = var.database.dsn_secret_id
    }, {
    name                = "cost-pseudonym-key"
    identity            = var.identity.runtime_resource_id
    key_vault_secret_id = var.cost_pseudonym_key_secret_id
    }], trimspace(var.operator_request_receipts.operator_signing_seed_secret_id) == "" ? [] : [{
    name                = "operator-request-operator-signing-seed"
    identity            = var.identity.runtime_resource_id
    key_vault_secret_id = var.operator_request_receipts.operator_signing_seed_secret_id
    }], var.notification_receipt_secret_id == "" ? [] : [{
    name                = "notification-receipt-secret"
    identity            = var.identity.runtime_resource_id
    key_vault_secret_id = var.notification_receipt_secret_id
    }], var.hil_callback.enabled ? concat([{
      name                = "hil-callback-signing-secret"
      identity            = var.identity.runtime_resource_id
      key_vault_secret_id = var.hil_callback.signing_secret_id
      }], var.hil_callback.teams_application_id != "" ? [{
      name                = "hil-teams-principal-map"
      identity            = var.identity.runtime_resource_id
      key_vault_secret_id = var.hil_callback.teams_principal_map_secret_id
      }] : [], var.hil_callback.slack_team_id != "" ? [{
      name                = "hil-slack-principal-map"
      identity            = var.identity.runtime_resource_id
      key_vault_secret_id = var.hil_callback.slack_principal_map_secret_id
  }] : []) : [])
  environment = concat([
    { name = "FDAI_DATABASE_URL", secret_name = "database-dsn" },
    { name = "FDAI_COST_PSEUDONYM_KEY", secret_name = "cost-pseudonym-key" },
    { name = "POSTGRES_HOST", value = var.database.host },
    { name = "FDAI_DATABASE_ROLE", value = var.database.role },
    { name = "PGOPTIONS", value = "-c role=${var.database.role}" },
    { name = "FDAI_EXECUTION_VENUE", value = "deployed" },
    { name = "RUNTIME_ENV", value = var.runtime_env },
    { name = "FDAI_MI_CLIENT_ID", value = var.identity.runtime_client_id },
    { name = "FDAI_COMMAND_MI_CLIENT_ID", value = var.identity.command_client_id },
    { name = "FDAI_KAFKA_BOOTSTRAP_SERVERS", value = var.platform.kafka_bootstrap_servers },
    { name = "KAFKA_TOPIC_EVENTS", value = var.event_topics.events },
    { name = "FDAI_SEMANTIC_TURN_REQUEST_TOPIC", value = var.event_topics.semantic_requests },
    { name = "FDAI_SEMANTIC_TURN_PROJECTION_TOPIC", value = var.event_topics.semantic_projections },
    { name = "FDAI_SEMANTIC_TURN_PHYSICAL_TOPIC", value = var.event_topics.semantic_physical },
    { name = "FDAI_SEMANTIC_TURN_OUTBOX_NAMESPACE", value = "operator-api" },
    { name = "FDAI_READ_INVESTIGATION_REQUEST_TOPIC", value = var.event_topics.read_investigation_requests },
    { name = "FDAI_INCIDENT_INTERVENTION_REQUEST_TOPIC", value = var.event_topics.incident_intervention_requests },
    { name = "FDAI_READ_INVESTIGATION_COMPLETION_TOPIC", value = var.event_topics.read_investigation_completions },
    { name = "FDAI_READ_INVESTIGATION_COMPLETION_CONSUMER_GROUP_ID", value = "operator-read-investigation-completion-v1" },
    { name = "FDAI_HIL_DECISION_TOPIC", value = var.event_topics.hil_decisions },
    { name = "FDAI_NOTIFICATION_RECEIPT_TOPIC", value = var.event_topics.notification_receipts },
    { name = "FDAI_ENTRA_TENANT_ID", value = var.auth.tenant_id },
    { name = "FDAI_API_AUDIENCE", value = var.auth.api_audience },
    { name = "FDAI_RBAC_READERS_GROUP_ID", value = var.rbac.readers_group_id },
    { name = "FDAI_RBAC_CONTRIBUTORS_GROUP_ID", value = var.rbac.contributors_group_id },
    { name = "FDAI_RBAC_APPROVERS_GROUP_ID", value = var.rbac.approvers_group_id },
    { name = "FDAI_RBAC_OWNERS_GROUP_ID", value = var.rbac.owners_group_id },
    { name = "FDAI_RBAC_BREAK_GLASS_GROUP_ID", value = var.rbac.break_glass_group_id },
    { name = "FDAI_OPERATOR_API_CORS_ALLOW_ORIGINS", value = var.cors_allow_origins },
    { name = "FDAI_OPERATOR_SERVICE_PORT", value = tostring(var.health.port) },
    ], var.llm == null ? [] : [
    # The same settings that deploy-console-azure.sh binds to this service.
    { name = "AZURE_CLIENT_ID", value = var.identity.runtime_client_id },
    { name = "AZURE_OPENAI_ENDPOINT", value = trimspace(var.llm.endpoint) },
    { name = "FDAI_LLM_ENDPOINT", value = trimspace(var.llm.endpoint) },
    { name = "AZURE_OPENAI_DEPLOYMENT_NAME", value = var.llm.deployment_name },
    { name = "AZURE_OPENAI_API_VERSION", value = var.llm.api_version },
    { name = "LLM_MODE", value = "azure" },
    { name = "FDAI_NARRATOR_AUTO_SELECT", value = var.llm.narrator_auto_select ? "1" : "0" },
    ], trimspace(var.operator_request_receipts.operator_signing_seed_secret_id) == "" ? [] : [
    { name = "FDAI_OPERATOR_REQUEST_OPERATOR_SIGNING_SEED", secret_name = "operator-request-operator-signing-seed" },
    { name = "FDAI_OPERATOR_REQUEST_RECEIPT_PRODUCER_ID", value = var.operator_request_receipts.producer_id },
    ], trimspace(var.runtime_call_evidence.caller_resource_id) == "" ? [] : [
    { name = "FDAI_RUNTIME_CALL_CALLER_RESOURCE_ID", value = var.runtime_call_evidence.caller_resource_id },
    { name = "FDAI_RUNTIME_CALL_TARGET_RESOURCE_ID", value = var.runtime_call_evidence.target_resource_id },
    ], var.notification_receipt_secret_id == "" ? [] : [
    { name = "FDAI_NOTIFICATION_RECEIPT_SECRET", secret_name = "notification-receipt-secret" },
    ], var.hil_callback.enabled ? concat([
      { name = "FDAI_CHATOPS_WEBHOOK_SECRET", secret_name = "hil-callback-signing-secret" },
      ], var.hil_callback.teams_application_id != "" ? [
      { name = "FDAI_TEAMS_APPLICATION_ID", value = var.hil_callback.teams_application_id },
      { name = "FDAI_TEAMS_TENANT_ID", value = var.hil_callback.teams_tenant_id },
      { name = "FDAI_TEAMS_APPROVAL_TEAM_ID", value = var.hil_callback.teams_approval_team_id },
      { name = "FDAI_TEAMS_APPROVAL_CHANNEL_ID", value = var.hil_callback.teams_approval_channel_id },
      { name = "FDAI_TEAMS_ALLOWED_SERVICE_URLS_JSON", value = var.hil_callback.teams_allowed_service_urls },
      { name = "FDAI_TEAMS_JWKS_URL", value = var.hil_callback.teams_jwks_url },
      { name = "FDAI_TEAMS_PRINCIPAL_MAP_JSON", secret_name = "hil-teams-principal-map" },
      ] : [], var.hil_callback.slack_team_id != "" ? [
      { name = "FDAI_SLACK_TEAM_ID", value = var.hil_callback.slack_team_id },
      { name = "FDAI_SLACK_PRINCIPAL_MAP_JSON", secret_name = "hil-slack-principal-map" },
  ] : []) : [])
  health            = var.health
  ingress           = { external_enabled = true, target_port = var.health.port }
  scaling           = var.scaling
  component         = "operator-service"
  rollback_strategy = var.rollback.strategy
  tags              = var.tags
}

locals {
  channel_edge_enabled_channels = join(",", compact([
    var.channel_edge.slack_enabled ? "slack" : "",
    var.channel_edge.teams_enabled ? "teams" : "",
  ]))
  channel_edge_secrets = concat(
    [
      {
        name                = "edge-database-dsn"
        identity            = var.identity.edge_resource_id
        key_vault_secret_id = var.database.dsn_secret_id
      },
      {
        name                = "edge-principal-scopes"
        identity            = var.identity.edge_resource_id
        key_vault_secret_id = var.channel_edge.principal_scopes_secret_id
      },
    ],
    var.channel_edge.slack_enabled ? [
      {
        name                = "slack-signing-secret"
        identity            = var.identity.edge_resource_id
        key_vault_secret_id = var.channel_edge.slack_signing_secret_id
      },
      {
        name                = "slack-bot-token"
        identity            = var.identity.edge_resource_id
        key_vault_secret_id = var.channel_edge.slack_bot_token_secret_id
      },
      {
        name                = "slack-principal-map"
        identity            = var.identity.edge_resource_id
        key_vault_secret_id = var.channel_edge.slack_principal_map_secret_id
      },
    ] : [],
    var.channel_edge.teams_enabled ? [
      {
        name                = "teams-principal-map"
        identity            = var.identity.edge_resource_id
        key_vault_secret_id = var.channel_edge.teams_principal_map_secret_id
      },
    ] : [],
  )
  channel_edge_environment = concat(
    [
      { name = "FDAI_DATABASE_URL", secret_name = "edge-database-dsn" },
      { name = "POSTGRES_HOST", value = var.database.host },
      { name = "FDAI_DATABASE_ROLE", value = var.database.role },
      { name = "PGOPTIONS", value = "-c role=${var.database.role}" },
      { name = "FDAI_EXECUTION_VENUE", value = "deployed" },
      { name = "RUNTIME_ENV", value = var.runtime_env },
      { name = "FDAI_CHANNEL_EDGE_MI_CLIENT_ID", value = var.identity.edge_client_id },
      { name = "FDAI_CHANNEL_EDGE_ENABLED_CHANNELS", value = local.channel_edge_enabled_channels },
      { name = "FDAI_CHANNEL_EDGE_PRINCIPAL_SCOPES_JSON", secret_name = "edge-principal-scopes" },
      { name = "FDAI_KAFKA_BOOTSTRAP_SERVERS", value = var.platform.kafka_bootstrap_servers },
      { name = "FDAI_SEMANTIC_TURN_REQUEST_TOPIC", value = var.event_topics.semantic_requests },
      { name = "FDAI_SEMANTIC_TURN_PROJECTION_TOPIC", value = var.event_topics.semantic_projections },
      { name = "FDAI_SEMANTIC_TURN_PHYSICAL_TOPIC", value = var.event_topics.semantic_physical },
      { name = "FDAI_SEMANTIC_TURN_OUTBOX_NAMESPACE", value = "operator-channel-edge" },
      { name = "FDAI_READ_INVESTIGATION_REQUEST_TOPIC", value = var.event_topics.read_investigation_requests },
      { name = "FDAI_READ_INVESTIGATION_COMPLETION_TOPIC", value = var.event_topics.read_investigation_completions },
      { name = "FDAI_READ_INVESTIGATION_COMPLETION_CONSUMER_GROUP_ID", value = "operator-read-investigation-completion-v1" },
      { name = "FDAI_CHANNEL_EDGE_PORT", value = tostring(var.channel_edge.health.port) },
    ],
    var.channel_edge.slack_enabled ? [
      { name = "FDAI_SLACK_SIGNING_SECRET", secret_name = "slack-signing-secret" },
      { name = "FDAI_SLACK_BOT_TOKEN", secret_name = "slack-bot-token" },
      { name = "FDAI_SLACK_TEAM_ID", value = var.channel_edge.slack_team_id },
      { name = "FDAI_SLACK_PRINCIPAL_MAP_JSON", secret_name = "slack-principal-map" },
    ] : [],
    var.channel_edge.teams_enabled ? [
      { name = "FDAI_TEAMS_APPLICATION_ID", value = var.channel_edge.teams_application_id },
      { name = "FDAI_TEAMS_TENANT_ID", value = var.channel_edge.teams_tenant_id },
      { name = "FDAI_TEAMS_PRINCIPAL_MAP_JSON", secret_name = "teams-principal-map" },
      { name = "FDAI_TEAMS_ALLOWED_SERVICE_URLS_JSON", value = var.channel_edge.teams_allowed_service_urls },
      { name = "FDAI_TEAMS_JWKS_URL", value = var.channel_edge.teams_jwks_url },
    ] : [],
    var.channel_edge.attachments_enabled ? concat([
      { name = "FDAI_CHANNEL_ATTACHMENTS_ENABLED", value = "1" },
      { name = "FDAI_CHANNEL_ATTACHMENT_INTAKE_ORIGIN", value = var.channel_edge.attachment_intake_origin },
      { name = "FDAI_CHANNEL_ATTACHMENT_INTAKE_AUDIENCE", value = var.channel_edge.attachment_intake_audience },
      { name = "FDAI_CHANNEL_ATTACHMENT_CLIENT_ID", value = var.identity.edge_client_id },
      { name = "FDAI_CHANNEL_ATTACHMENT_SCRATCH_DIR", value = var.channel_edge.attachment_scratch_dir },
      { name = "FDAI_CHANNEL_ATTACHMENT_SCRATCH_ENCRYPTED", value = "1" },
      { name = "FDAI_CHANNEL_ATTACHMENT_MAX_CONTENT_BYTES", value = tostring(var.channel_edge.attachment_max_content_bytes) },
      ], var.channel_edge.slack_enabled ? [
      { name = "FDAI_SLACK_FILES_INFO_URL", value = var.channel_edge.slack_files_info_url },
      { name = "FDAI_SLACK_ATTACHMENT_METADATA_HOSTS_JSON", value = var.channel_edge.slack_metadata_hosts_json },
      { name = "FDAI_SLACK_ATTACHMENT_DOWNLOAD_HOSTS_JSON", value = var.channel_edge.slack_download_hosts_json },
      ] : [], var.channel_edge.teams_enabled ? [
      { name = "FDAI_TEAMS_ATTACHMENT_URL_TEMPLATE", value = var.channel_edge.teams_attachment_url_template },
      { name = "FDAI_TEAMS_ATTACHMENT_AUDIENCE", value = var.channel_edge.teams_attachment_audience },
      { name = "FDAI_TEAMS_ATTACHMENT_HOSTS_JSON", value = var.channel_edge.teams_attachment_hosts_json },
      { name = "FDAI_TEAMS_ATTACHMENT_AUDIENCES_JSON", value = var.channel_edge.teams_attachment_audiences_json },
    ] : []) : [],
  )
}

resource "terraform_data" "channel_edge_contract" {
  count = var.channel_edge.enabled ? 1 : 0

  lifecycle {
    precondition {
      condition     = var.identity.edge_resource_id != "" && var.identity.edge_client_id != ""
      error_message = "Enabled channel_edge requires one dedicated non-executor workload identity."
    }
    precondition {
      condition     = var.event_topics.semantic_requests != "" && var.event_topics.semantic_projections != ""
      error_message = "Enabled channel_edge requires semantic request and projection topics."
    }
  }
}

module "channel_edge" {
  count  = var.channel_edge.enabled ? 1 : 0
  source = "../../../_modules/container-app"

  name                 = var.channel_edge.name
  platform             = var.platform
  image                = var.image
  identity_ids         = [var.identity.edge_resource_id]
  registry_identity_id = var.identity.edge_resource_id
  command              = ["fdai-operator-channel-edge"]
  args                 = []
  secrets              = local.channel_edge_secrets
  environment          = local.channel_edge_environment
  health               = var.channel_edge.health
  ingress              = { external_enabled = true, target_port = var.channel_edge.health.port }
  scaling              = var.channel_edge.scaling
  component            = "operator-channel-edge"
  rollback_strategy    = var.rollback.strategy
  tags                 = var.tags
  depends_on           = [terraform_data.channel_edge_contract]
}
