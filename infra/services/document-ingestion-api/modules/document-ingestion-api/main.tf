# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

locals {
  stewardship_enabled       = var.stewardship_gitops.enabled
  stewardship_app_enabled   = local.stewardship_enabled && var.stewardship_gitops.auth_mode == "github_app"
  stewardship_token_enabled = local.stewardship_enabled && var.stewardship_gitops.auth_mode == "static_token"
}

module "container_app" {
  source = "../../../_modules/container-app"

  name                 = var.name
  platform             = var.platform
  image                = var.image
  identity_ids         = [var.identity.resource_id]
  registry_identity_id = var.identity.resource_id
  command              = ["fdai-document-ingestion-api"]
  args                 = []
  secrets = concat([{
    name                = "database-dsn"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.database.dsn_secret_id
    }], local.stewardship_token_enabled ? [{
    name                = "stewardship-gitops-token"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.stewardship_gitops.token_secret_id
    }] : [], local.stewardship_app_enabled ? [{
    name                = "stewardship-github-app-private-key"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.stewardship_gitops.app_private_key_secret_id
    }] : [], local.stewardship_enabled ? [{
    name                = "stewardship-github-webhook-secret"
    identity            = var.identity.resource_id
    key_vault_secret_id = var.stewardship_gitops.webhook_secret_id
  }] : [])
  environment = concat([
    { name = "FDAI_DATABASE_URL", secret_name = "database-dsn" },
    { name = "POSTGRES_HOST", value = var.database.host },
    { name = "FDAI_DATABASE_ROLE", value = var.database.role },
    { name = "PGOPTIONS", value = "-c role=${var.database.role}" },
    { name = "FDAI_INGESTION_DEPLOYMENT_ROLE", value = "api" },
    { name = "FDAI_INGESTION_COHOST_WORKER", value = "0" },
    { name = "FDAI_EXECUTION_VENUE", value = "deployed" },
    { name = "RUNTIME_ENV", value = var.runtime_env },
    { name = "FDAI_MI_CLIENT_ID", value = var.identity.client_id },
    { name = "FDAI_ENTRA_TENANT_ID", value = var.auth.tenant_id },
    { name = "FDAI_API_AUDIENCE", value = var.auth.api_audience },
    { name = "FDAI_RBAC_READERS_GROUP_ID", value = var.rbac.readers_group_id },
    { name = "FDAI_RBAC_CONTRIBUTORS_GROUP_ID", value = var.rbac.contributors_group_id },
    { name = "FDAI_RBAC_APPROVERS_GROUP_ID", value = var.rbac.approvers_group_id },
    { name = "FDAI_RBAC_OWNERS_GROUP_ID", value = var.rbac.owners_group_id },
    { name = "FDAI_RBAC_BREAK_GLASS_GROUP_ID", value = var.rbac.break_glass_group_id },
    { name = "FDAI_INGESTION_CORS_ALLOW_ORIGINS", value = var.cors_allow_origins },
    { name = "FDAI_KAFKA_BOOTSTRAP_SERVERS", value = var.platform.kafka_bootstrap_servers },
    { name = "FDAI_DOCUMENT_EVENT_TOPIC", value = var.event_topics.pipeline_stages },
    { name = "FDAI_EMBEDDING_ENDPOINT", value = var.embedding.endpoint },
    { name = "FDAI_EMBEDDING_DEPLOYMENT", value = var.embedding.deployment },
    { name = "FDAI_ADLS_ACCOUNT_NAME", value = var.document_store.account_name },
    { name = "FDAI_ADLS_ACCOUNT_URL", value = var.document_store.account_url },
    { name = "FDAI_ADLS_SOURCE_FILE_SYSTEM", value = var.document_store.source_file_system },
    ], local.stewardship_enabled ? [
    { name = "FDAI_STEWARDSHIP_GITHUB_WEBHOOK_ENABLED", value = "1" },
    { name = "FDAI_STEWARDSHIP_REPOSITORY_INTAKE_ENABLED", value = "1" },
    { name = "FDAI_GITOPS_OWNER", value = var.stewardship_gitops.owner },
    { name = "FDAI_GITOPS_REPO", value = var.stewardship_gitops.repo },
    { name = "FDAI_GITHUB_WEBHOOK_SECRET", secret_name = "stewardship-github-webhook-secret" },
    ] : [], local.stewardship_token_enabled ? [
    { name = "FDAI_GITOPS_TOKEN", secret_name = "stewardship-gitops-token" },
    ] : local.stewardship_app_enabled ? [
    { name = "FDAI_GITHUB_APP_CLIENT_ID", value = var.stewardship_gitops.app_client_id },
    { name = "FDAI_GITHUB_APP_INSTALLATION_ID", value = var.stewardship_gitops.app_installation_id },
    { name = "FDAI_GITHUB_APP_PRIVATE_KEY", secret_name = "stewardship-github-app-private-key" },
    ] : [], var.sharepoint_connector.enabled ? [
    { name = "FDAI_SHAREPOINT_CONNECTOR_ENABLED", value = "1" },
    { name = "FDAI_SHAREPOINT_CONNECTOR_ID", value = var.sharepoint_connector.connector_id },
    { name = "FDAI_SHAREPOINT_TARGET_TENANT_ID", value = var.sharepoint_connector.target_tenant_id },
    { name = "FDAI_SHAREPOINT_CLIENT_ID", value = var.sharepoint_connector.client_id },
    { name = "FDAI_SHAREPOINT_SITE_ID", value = var.sharepoint_connector.site_id },
    { name = "FDAI_SHAREPOINT_DRIVE_ID", value = var.sharepoint_connector.drive_id },
    { name = "FDAI_SHAREPOINT_COLLECTION_ID", value = var.sharepoint_connector.collection_id },
    { name = "FDAI_SHAREPOINT_ACCESS_DESCRIPTOR_REF", value = var.sharepoint_connector.access_descriptor_ref },
    { name = "FDAI_SHAREPOINT_READER_GROUPS", value = var.sharepoint_connector.reader_groups },
    { name = "FDAI_SHAREPOINT_RETENTION_POLICY_VERSION", value = var.sharepoint_connector.retention_policy },
    { name = "FDAI_SHAREPOINT_PURPOSES", value = var.sharepoint_connector.purposes },
    { name = "FDAI_SHAREPOINT_DOWNLOAD_HOST_SUFFIXES", value = var.sharepoint_connector.download_host_suffixes },
  ] : [])
  health            = var.health
  ingress           = { external_enabled = true, target_port = var.health.port }
  scaling           = var.scaling
  component         = "document-ingestion-api"
  rollback_strategy = var.rollback.strategy
  tags              = var.tags
}

resource "terraform_data" "channel_intake_contract" {
  count = var.channel_intake.enabled ? 1 : 0

  lifecycle {
    precondition {
      condition     = var.database.role == "fdai_ingestion_api"
      error_message = "Enabled channel_intake requires the fdai_ingestion_api database role."
    }
    precondition {
      condition     = var.identity.resource_id != "" && var.identity.client_id != ""
      error_message = "Enabled channel_intake requires the ingestion workload identity."
    }
    precondition {
      condition     = var.auth.tenant_id != "" && var.auth.api_audience != ""
      error_message = "Enabled channel_intake requires one exact Entra tenant and audience."
    }
  }
}

module "channel_intake" {
  count  = var.channel_intake.enabled ? 1 : 0
  source = "../../../_modules/container-app"

  name                 = var.channel_intake.name
  platform             = var.platform
  image                = var.image
  identity_ids         = [var.identity.resource_id]
  registry_identity_id = var.identity.resource_id
  command              = ["fdai-document-channel-intake"]
  args                 = []
  secrets = [
    {
      name                = "channel-intake-database-dsn"
      identity            = var.identity.resource_id
      key_vault_secret_id = var.database.dsn_secret_id
    },
    {
      name                = "channel-intake-principal-scopes"
      identity            = var.identity.resource_id
      key_vault_secret_id = var.channel_intake.principal_scopes_secret_id
    },
  ]
  environment = [
    { name = "FDAI_DATABASE_URL", secret_name = "channel-intake-database-dsn" },
    { name = "POSTGRES_HOST", value = var.database.host },
    { name = "FDAI_DATABASE_ROLE", value = "fdai_ingestion_api" },
    { name = "PGOPTIONS", value = "-c role=fdai_ingestion_api" },
    { name = "FDAI_INGESTION_DEPLOYMENT_ROLE", value = "channel-intake" },
    { name = "FDAI_EXECUTION_VENUE", value = "deployed" },
    { name = "RUNTIME_ENV", value = var.runtime_env },
    { name = "FDAI_MI_CLIENT_ID", value = var.identity.client_id },
    { name = "FDAI_ENTRA_TENANT_ID", value = var.auth.tenant_id },
    { name = "FDAI_CHANNEL_ATTACHMENT_API_AUDIENCE", value = var.auth.api_audience },
    { name = "FDAI_CHANNEL_EDGE_CLIENT_ID", value = var.channel_intake.edge_client_id },
    { name = "FDAI_CHANNEL_ATTACHMENT_PRINCIPAL_SCOPES_JSON", secret_name = "channel-intake-principal-scopes" },
    { name = "FDAI_CHANNEL_ATTACHMENT_COLLECTION_ID", value = var.channel_intake.collection_id },
    { name = "FDAI_CHANNEL_ATTACHMENT_ACCESS_DESCRIPTOR_REF", value = var.channel_intake.access_descriptor_ref },
    { name = "FDAI_CHANNEL_ATTACHMENT_READER_GROUPS", value = var.channel_intake.reader_groups },
    { name = "FDAI_CHANNEL_ATTACHMENT_RETENTION_POLICY_VERSION", value = var.channel_intake.retention_policy },
    { name = "FDAI_CHANNEL_ATTACHMENT_MAX_CONTENT_BYTES", value = tostring(var.channel_intake.max_content_bytes) },
    { name = "FDAI_KAFKA_BOOTSTRAP_SERVERS", value = var.platform.kafka_bootstrap_servers },
    { name = "FDAI_DOCUMENT_EVENT_TOPIC", value = var.event_topics.pipeline_stages },
    { name = "FDAI_ADLS_ACCOUNT_URL", value = var.document_store.account_url },
    { name = "FDAI_ADLS_SOURCE_FILE_SYSTEM", value = var.document_store.source_file_system },
  ]
  health            = var.channel_intake.health
  ingress           = { external_enabled = false, target_port = 8000 }
  scaling           = var.channel_intake.scaling
  component         = "document-channel-intake"
  rollback_strategy = var.rollback.strategy
  tags              = var.tags
  depends_on        = [terraform_data.channel_intake_contract]
}
