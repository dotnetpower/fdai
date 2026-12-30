# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Standard output contract - every module surfaces its handles here so
# the composition layer stays swap-blind.

output "resource_group_name" {
  description = "The RG holding every provisioned resource."
  value       = module.resource_group.name
}

output "executor_identity_resource_id" {
  description = "User-assigned Managed Identity resource id (assign roles against this)."
  value       = module.identity.resource_id
}

output "executor_identity_principal_id" {
  description = "OID of the executor MI (used in role assignments)."
  value       = module.identity.principal_id
}

output "rca_reader_identity" {
  description = "Dedicated Activity Log reader identity for the split Core service handoff."
  value = {
    resource_id  = module.rca_reader_identity.resource_id
    client_id    = module.rca_reader_identity.client_id
    principal_id = module.rca_reader_identity.principal_id
  }
}

output "operational_evidence_verifier_identity" {
  description = "Dedicated non-executor verifier identity. Null while the opt-in workload is disabled."
  value = var.enable_operational_evidence_verifier ? {
    resource_id  = module.operational_evidence_verifier_identity[0].resource_id
    client_id    = module.operational_evidence_verifier_identity[0].client_id
    principal_id = module.operational_evidence_verifier_identity[0].principal_id
  } : null
}

output "isolated_executor_shadow" {
  description = "Shadow-only isolated Executor deployment handles. Null while disabled."
  value = var.enable_isolated_executor ? {
    app_id                = "/subscriptions/${data.azurerm_client_config.current.subscription_id}/resourceGroups/${module.resource_group.name}/providers/Microsoft.App/containerApps/ca-${var.workload}${local.full_suffix}-executor"
    app_name              = "ca-${var.workload}${local.full_suffix}-executor"
    identity_resource_id  = module.isolated_executor_identity[0].resource_id
    identity_principal_id = module.isolated_executor_identity[0].principal_id
  } : null
}

output "log_workspace_id" {
  description = "Log Analytics workspace id (App Insights binds here)."
  value       = module.log_analytics.workspace_id
}

output "log_workspace_customer_id" {
  description = <<-EOT
    Log Analytics workspace **customer GUID** (the ``workspace_id``
    attribute on ``azurerm_log_analytics_workspace``, NOT the ARM
    resource id). Threaded into the core app as
    ``FDAI_MONITOR_WORKSPACE_ID`` so ``wire_azure_container`` auto-binds
    ``AzureMonitorLogsMetricProvider`` at composition time.
  EOT
  value       = module.log_analytics.workspace_customer_id
}

output "container_registry_login_server" {
  description = "ACR login server (pin images by digest via this host)."
  value       = module.container_registry.login_server
}

output "container_registry_name" {
  description = "ACR resource name used by contributor image builds."
  value       = "cr${var.workload}${local.acr_suffix}${var.resource_name_suffix}"
}

output "key_vault_uri" {
  description = "Key Vault URI. Runtime reads secrets via Container Apps native secret + KV reference."
  value       = module.key_vault.uri
}

output "key_vault_id" {
  description = "Key Vault resource id for separately stateful runtime components."
  value       = module.key_vault.id
}

output "application_insights_connection_string_secret_name" {
  description = "Key Vault secret name containing the Application Insights connection string."
  value       = "fdai-application-insights-connection-string"
}

output "cost_pseudonym_key_secret_name" {
  description = "Key Vault secret name containing the persistent Cost Governance pseudonym key."
  value       = try(azurerm_key_vault_secret.cost_pseudonym_key[0].name, "")
}

output "cost_pseudonym_key_secret_id" {
  description = "Versioned Key Vault secret id containing the Cost Governance pseudonym key."
  value       = try(azurerm_key_vault_secret.cost_pseudonym_key[0].id, "")
}

output "resolved_models_sha256" {
  description = "Resolved-model artifact digest applied to the current runtime revision."
  value       = var.resolved_models_sha256
}

output "installation_binding" {
  description = "Digest that binds this installation's Trial record and installation entitlement."
  value       = local.installation_binding
}

output "installation_created_at" {
  description = "Terraform-recorded first-apply time that anchors the Trial window."
  value       = local.installation_created_at
}

output "event_bus_kafka_bootstrap" {
  description = "Kafka bootstrap host:port for the Event Hubs endpoint on :9093."
  value       = module.event_bus.kafka_bootstrap
}

output "event_bus_operational_kafka_bootstrap" {
  description = "Kafka bootstrap host:port for isolated canary and raw inventory traffic."
  value       = module.event_bus_auxiliary.kafka_bootstrap
}

output "event_bus_topics" {
  description = "Provisioned primary topic names."
  value       = module.event_bus.topics
}

output "event_bus_semantic_topics" {
  description = "Logical Operator/Core topic names multiplexed over the physical event bus."
  value = [
    local.semantic_turn_request_topic,
    local.semantic_turn_projection_topic,
    local.read_investigation_request_topic,
  ]
}

output "event_bus_semantic_physical_topic" {
  description = "Provisioned physical Event Hub carrying semantic-turn logical topics."
  value       = local.semantic_turn_physical_topic
}

output "event_bus_operating_model_topic" {
  description = "Logical operating-model topic multiplexed over the semantic physical Event Hub."
  value       = local.operating_model_topic
}

output "event_bus_auxiliary_topics" {
  description = "Provisioned auxiliary topic names used by stage, approval, and inventory ingress."
  value       = keys(module.event_bus.auxiliary_topic_ids)
}

output "notification_receipt_secret_id" {
  description = "Versionless Key Vault secret id used by the Operator notification receipt ingress. Empty when receipt ingress is disabled."
  value = (
    var.notification_receipt_secret != ""
    ? azurerm_key_vault_secret.notification_receipt_secret[0].resource_versionless_id
    : ""
  )
  sensitive = true
}

output "event_bus_operational_topics" {
  description = "Provisioned canary, canary DLQ, and raw inventory topic names."
  value       = keys(module.event_bus_auxiliary.all_topic_ids)
}

output "postgres_fqdn" {
  description = "PostgreSQL Flexible Server fully qualified domain name."
  value       = module.state_store.fqdn
}

output "postgres_database" {
  description = "Postgres database name (pgvector-enabled)."
  value       = module.state_store.database_name
}

output "application_vnet_id" {
  description = "Application VNet id for AKS or detailed private networking."
  value       = var.enable_private_networking || var.compute_kind == "aks" ? module.network[0].vnet_id : null
}

output "aks_subnet_id" {
  description = "AKS node subnet id, or null unless the AKS runtime is selected."
  value       = var.compute_kind == "aks" ? module.network[0].aks_subnet_id : null
}

output "aks_api_server_subnet_id" {
  description = "AKS API Server VNet Integration subnet id, or null unless the AKS runtime is selected."
  value       = var.compute_kind == "aks" ? module.network[0].aks_api_server_subnet_id : null
}

output "container_registry_id" {
  description = "Container Registry resource id for runtime-specific pull authorization."
  value       = module.container_registry.id
}

output "runtime_identity_bindings" {
  description = "Workload identities consumed by a separately stateful runtime renderer."
  value = {
    core = {
      resource_id  = module.identity.resource_id
      client_id    = module.identity.client_id
      principal_id = module.identity.principal_id
    }
    operator = var.enable_operator_api ? {
      resource_id  = module.operator_api_identity[0].resource_id
      client_id    = module.operator_api_identity[0].client_id
      principal_id = module.operator_api_identity[0].principal_id
    } : null
    command = var.enable_operator_api ? {
      resource_id  = module.command_api_identity[0].resource_id
      client_id    = module.command_api_identity[0].client_id
      principal_id = module.command_api_identity[0].principal_id
    } : null
    executor = var.enable_isolated_executor ? {
      resource_id  = module.isolated_executor_identity[0].resource_id
      client_id    = module.isolated_executor_identity[0].client_id
      principal_id = module.isolated_executor_identity[0].principal_id
    } : null
    ingestion = var.enable_document_ingestion ? {
      resource_id  = module.ingestion_identity[0].resource_id
      client_id    = module.ingestion_identity[0].client_id
      principal_id = module.ingestion_identity[0].principal_id
    } : null
    ingestion_worker = var.enable_document_ingestion && !var.ingestion_cohost_worker ? {
      resource_id  = module.ingestion_worker_identity[0].resource_id
      client_id    = module.ingestion_worker_identity[0].client_id
      principal_id = module.ingestion_worker_identity[0].principal_id
    } : null
    inventory = {
      resource_id  = module.inventory_identity.resource_id
      client_id    = module.inventory_identity.client_id
      principal_id = module.inventory_identity.principal_id
    }
    canary = {
      resource_id  = module.canary_identity.resource_id
      client_id    = module.canary_identity.client_id
      principal_id = module.canary_identity.principal_id
    }
    operational_evidence_verifier = var.enable_operational_evidence_verifier ? {
      resource_id  = module.operational_evidence_verifier_identity[0].resource_id
      client_id    = module.operational_evidence_verifier_identity[0].client_id
      principal_id = module.operational_evidence_verifier_identity[0].principal_id
    } : null
    notification = var.enable_email_notifications ? {
      resource_id  = module.notification_identity[0].resource_id
      client_id    = module.notification_identity[0].client_id
      principal_id = module.notification_identity[0].principal_id
    } : null
  }
}

output "notification_email_binding" {
  description = "Non-secret ACS Email endpoint and sender for a separately stateful runtime renderer. Null unless email notifications are enabled; recipients are a private input and are never an output."
  value = var.enable_email_notifications ? {
    endpoint       = "https://${azurerm_communication_service.notifications[0].hostname}"
    sender_address = "DoNotReply@${azurerm_email_communication_service_domain.notifications[0].from_sender_domain}"
  } : null
}

output "container_app_environment_id" {
  description = "Container Apps Environment resource id."
  value       = module.compute.environment_id
}

output "core_app_name" {
  description = "Core Container App resource name."
  value       = module.compute.core_app_name
}

output "contributor_core_service_tfvars" {
  description = "Private complete Core service input for the public-network dev quickstart. Null for private, non-dev, or model-free platform plans."
  sensitive   = true
  value = var.env == "dev" && !var.enable_private_networking && var.enable_llm ? {
    name  = module.compute.core_app_name
    image = var.core_image
    platform = {
      resource_group_name                 = module.resource_group.name
      container_app_environment_id        = module.compute.environment_id
      acr_login_server                    = module.container_registry.login_server
      kafka_bootstrap_servers             = module.event_bus.kafka_bootstrap
      operational_kafka_bootstrap_servers = module.event_bus_auxiliary.kafka_bootstrap
    }
    bootstrap = {
      azure_tenant_id       = var.tenant_id
      azure_subscription_id = data.azurerm_client_config.current.subscription_id
      azure_region          = var.region
      postgres_host         = module.state_store.fqdn
      postgres_database     = module.state_store.database_name
    }
    identity = {
      resource_id = module.identity.resource_id
      client_id   = module.identity.client_id
      extra_resource_ids = concat(
        [module.rca_reader_identity.resource_id],
        local.core_vertical_identity_ids,
        var.enable_isolated_executor ? [module.inventory_identity.resource_id] : [],
        var.enable_email_notifications ? [module.notification_identity[0].resource_id] : [],
        var.enable_case_history ? [module.case_history_identity[0].resource_id] : [],
      )
    }
    rca_reader_identity = {
      resource_id = module.rca_reader_identity.resource_id
      client_id   = module.rca_reader_identity.client_id
    }
    event_topics = {
      canary                      = local.canary_topic
      events                      = local.event_topics[0]
      executor_command            = local.executor_command_topic
      executor_receipt            = local.executor_receipt_topic
      hil_decisions               = local.event_auxiliary_topics[0]
      inventory_raw               = local.inventory_raw_topic
      pipeline_stages             = local.event_auxiliary_topics[1]
      startup_probe               = local.startup_probe_topic
      semantic_requests           = local.semantic_turn_request_topic
      semantic_projections        = local.semantic_turn_projection_topic
      semantic_physical           = local.semantic_turn_physical_topic
      operating_model             = local.operating_model_topic
      read_investigation_requests = local.read_investigation_request_topic
    }
    database = {
      dsn_secret_id = azurerm_key_vault_secret.state_store_dsn.resource_versionless_id
      host          = module.state_store.fqdn
      role          = "fdai_core"
    }
    rollback = {
      strategy                 = "previous-revision"
      previous_image           = var.core_image
      max_unavailable_replicas = 0
    }
    runtime_env = var.env
    llm = {
      endpoint                   = local.primary_llm_endpoint
      model_endpoints            = local.llm_model_endpoints
      web_search_enabled         = false
      web_search_allowed_domains = []
      web_search_max_results     = 8
      web_search_timeout_seconds = 45
      resolved_models_digest     = var.resolved_models_sha256
    }
    observation_context = {
      enabled                              = var.enable_isolated_executor
      signing_seed_secret_id               = var.enable_isolated_executor ? azurerm_key_vault_secret.ohl_observation_signing_seed.id : ""
      executor_credential_lineage          = var.enable_isolated_executor ? "azure-managed-identity:${module.identity_finops[0].client_id}" : ""
      vm_start_executor_credential_lineage = var.enable_isolated_executor ? "azure-managed-identity:${module.identity_resilience[0].client_id}" : ""
      source_credential_lineage            = var.enable_isolated_executor ? "azure-managed-identity:${module.inventory_identity.client_id}" : ""
      source_identity_client_id            = var.enable_isolated_executor ? module.inventory_identity.client_id : ""
    }
    decision_evidence_container_url = (
      length(module.decision_evidence_storage) > 0
      ? module.decision_evidence_storage[0].container_url
      : ""
    )
    tags = local.tags
  } : null
}

output "runtime_call_evidence_binding" {
  description = "Exact deployed Operator-to-Core Resource IDs for authenticated runtime-call evidence."
  sensitive   = true
  value = var.enable_operator_api ? {
    caller_resource_id = "/subscriptions/${data.azurerm_client_config.current.subscription_id}/resourceGroups/${module.resource_group.name}/providers/Microsoft.App/containerApps/${module.operator_api[0].name}"
    target_resource_id = "/subscriptions/${data.azurerm_client_config.current.subscription_id}/resourceGroups/${module.resource_group.name}/providers/Microsoft.App/containerApps/${module.compute.core_app_name}"
  } : null
}

output "dev_operations_gateway_url" {
  description = "Authenticated development operations gateway URL. Empty when disabled."
  value       = length(azurerm_function_app_flex_consumption.dev_gateway) > 0 ? "https://${azurerm_function_app_flex_consumption.dev_gateway[0].default_hostname}" : ""
}

output "dev_operations_gateway_audience" {
  description = "Microsoft Entra audience for the development operations gateway. Empty when disabled."
  value       = length(azurerm_function_app_flex_consumption.dev_gateway) > 0 ? var.operator_api_audience : ""
}

output "dev_operations_gateway_app_name" {
  description = "Development operations Function App name. Empty when disabled."
  value       = length(azurerm_function_app_flex_consumption.dev_gateway) > 0 ? azurerm_function_app_flex_consumption.dev_gateway[0].name : ""
}

output "ohl_scale_out_evidence_target_id" {
  description = "Resource id of the dedicated development OHL scale-out evidence VMSS. Empty when disabled."
  value       = length(azurerm_linux_virtual_machine_scale_set.ohl_evidence) > 0 ? azurerm_linux_virtual_machine_scale_set.ohl_evidence[0].id : ""
}

output "ohl_scale_out_evidence_target_name" {
  description = "Name of the dedicated development OHL scale-out evidence VMSS. Empty when disabled."
  value       = length(azurerm_linux_virtual_machine_scale_set.ohl_evidence) > 0 ? azurerm_linux_virtual_machine_scale_set.ohl_evidence[0].name : ""
}

output "ohl_scale_out_evidence_proposal_job_name" {
  description = "Name of the manual proposal-only OHL Container Apps Job. Empty when disabled."
  value       = module.compute.ohl_evidence_proposal_job_name
}

output "ohl_observation_context_binding" {
  description = "Deployment-owned OHL observation binding and exact source identity for enable or removal."
  value = merge({
    enabled                     = var.enable_isolated_executor
    source_identity_client_id   = module.inventory_identity.client_id
    source_identity_resource_id = module.inventory_identity.resource_id
    }, var.enable_isolated_executor ? {
    signing_seed_secret_id               = azurerm_key_vault_secret.ohl_observation_signing_seed.id
    executor_credential_lineage          = "azure-managed-identity:${module.identity_finops[0].client_id}"
    vm_start_executor_credential_lineage = "azure-managed-identity:${module.identity_resilience[0].client_id}"
    source_credential_lineage            = "azure-managed-identity:${module.inventory_identity.client_id}"
  } : {})
}

output "operator_request_receipt_binding" {
  description = "Deployment-owned operator_request receipt signing seed secret references; trusted public keys are hydrated from these seeds by deployment tooling."
  value = {
    core_signing_seed_secret_id     = "https://${local.key_vault_name}.vault.azure.net/secrets/fdai-operator-request-core-signing-seed"
    operator_signing_seed_secret_id = "https://${local.key_vault_name}.vault.azure.net/secrets/fdai-operator-request-operator-signing-seed"
    core_producer_id                = "core-control-plane"
    operator_producer_id            = "operator-service"
  }
}

output "result_handle_binding" {
  description = "Deployment-owned Key Vault secret reference for the result-handle encryption key; set it as result_handles.key_secret_id in the Core service tfvars."
  value = {
    key_secret_id = "https://${local.key_vault_name}.vault.azure.net/secrets/fdai-result-handle-material"
  }
}

output "stewardship_gitops_binding" {
  description = "Deployment-owned stewardship delivery binding. Null when disabled; auth_mode console means Console-governed revisions with no Git host."
  value = var.enable_stewardship_governance ? {
    enabled                   = true
    owner                     = var.gitops_owner
    repo                      = var.gitops_repo
    auth_mode                 = !local.stewardship_gitops_configured ? "console" : (trimspace(nonsensitive(var.github_app_private_key)) != "" ? "github_app" : "static_token")
    token_secret_id           = trimspace(nonsensitive(var.gitops_token)) != "" ? azurerm_key_vault_secret.gitops_token[0].resource_versionless_id : ""
    app_client_id             = var.github_app_client_id
    app_installation_id       = var.github_app_installation_id
    app_private_key_secret_id = trimspace(nonsensitive(var.github_app_private_key)) != "" ? azurerm_key_vault_secret.github_app_private_key[0].resource_versionless_id : ""
    webhook_secret_id         = local.stewardship_gitops_configured ? azurerm_key_vault_secret.github_webhook_secret[0].resource_versionless_id : ""
  } : null
}

output "catalog_review_gitops_binding" {
  description = "Standalone draft-only catalog review GitHub App binding. Null when unselected."
  value = var.enable_catalog_review ? {
    enabled                   = true
    owner                     = var.gitops_owner
    repo                      = var.gitops_repo
    default_branch            = var.catalog_review_default_branch
    auth_mode                 = "github_app"
    app_client_id             = var.github_app_client_id
    app_installation_id       = var.github_app_installation_id
    app_private_key_secret_id = azurerm_key_vault_secret.github_app_private_key[0].resource_versionless_id
    permissions = {
      contents      = "write"
      issues        = "write"
      metadata      = "read"
      pull_requests = "write"
    }
  } : null
}

output "email_communication_service_id" {
  description = "ACS resource id for send-only A2/A4 notification delivery. Empty when email notifications are disabled."
  value       = length(azurerm_communication_service.notifications) > 0 ? azurerm_communication_service.notifications[0].id : ""
}

output "email_sender_address" {
  description = "Azure-managed sender address used by FDAI notifications. Empty when email notifications are disabled."
  value       = length(azurerm_email_communication_service_domain.notifications) > 0 ? "DoNotReply@${azurerm_email_communication_service_domain.notifications[0].from_sender_domain}" : ""
}

output "canary_job_name" {
  description = "Synthetic control-loop canary publisher Job name."
  value       = module.compute.canary_job_name
}

output "inventory_job_name" {
  description = "Scheduled inventory reconciliation Job name, or empty when disabled."
  value       = module.compute.inventory_job_name
}

output "provider_schema_job_id" {
  description = "Scheduled provider-schema watcher Job resource id, or null when disabled."
  value       = try(azurerm_container_app_job.provider_schema[0].id, null)
}

output "browser_evidence_cleanup_job_id" {
  description = "Scheduled browser-evidence cleanup Job resource id, or null when disabled."
  value       = module.compute.browser_evidence_cleanup_job_id
}

output "operational_history_lifecycle_job_id" {
  description = "Scheduled shadow operational-history lifecycle Job resource id, or null when disabled."
  value       = try(azurerm_container_app_job.operational_history_lifecycle[0].id, null)
}

output "measurement_baseline_job_name" {
  description = "Automated-baseline regression Container Apps Job name, or null when disabled."
  value       = try(module.measurement_runners[0].baseline_job_name, null)
}

output "measurement_growth_job_name" {
  description = "Pattern-growth intake Container Apps Job name, or null when disabled."
  value       = try(module.measurement_runners[0].growth_job_name, null)
}

output "measurement_operational_promotion_job_name" {
  description = "Operational-promotion measurement Job name, or null when disabled."
  value       = try(module.measurement_runners[0].operational_promotion_job_name, null)
}

output "cost_governance_collector_job_name" {
  description = "Cost Governance collector Job name, or null when absent."
  value       = try(azurerm_container_app_job.cost_governance_collector[0].name, null)
}

output "cost_governance_analyzer_job_name" {
  description = "Cost Governance analyzer Job name, or null when absent."
  value       = try(azurerm_container_app_job.cost_governance_analyzer[0].name, null)
}


# Per-vertical Managed Identities (phase-3 § Unified Control Loop).
output "identity_change_resource_id" {
  description = "Change Safety vertical Managed Identity resource id."
  value       = try(module.identity_change[0].resource_id, "")
}

output "identity_change_principal_id" {
  description = "Change Safety vertical MI object id (assign action-whitelist roles here)."
  value       = try(module.identity_change[0].principal_id, "")
}

output "identity_resilience_resource_id" {
  description = "Resilience vertical Managed Identity resource id."
  value       = try(module.identity_resilience[0].resource_id, "")
}

output "identity_resilience_principal_id" {
  description = "Resilience vertical MI object id."
  value       = try(module.identity_resilience[0].principal_id, "")
}

output "identity_finops_resource_id" {
  description = "FinOps vertical Managed Identity resource id."
  value       = try(module.identity_finops[0].resource_id, "")
}

output "identity_finops_principal_id" {
  description = "FinOps vertical MI object id."
  value       = try(module.identity_finops[0].principal_id, "")
}

# ---------------------------------------------------------------------------
# LLM (Azure OpenAI) - present only when a resolved OpenAI capability exists.
# One-of null-coalesce lets composition roots read the values without a
# conditional in every call site: an empty deployments map means "no LLM
# provisioned in this env".
# ---------------------------------------------------------------------------

output "llm_endpoint" {
  description = "AOAI account endpoint (custom-subdomain URL). Empty when no OpenAI capability resolved."
  value       = length(module.llm_azure_openai) > 0 ? module.llm_azure_openai[0].endpoint : ""
}

output "llm_model_endpoints" {
  description = "Account-qualified OpenAI and Foundry model endpoint origins. Empty when enable_llm=false."
  value       = local.llm_model_endpoints
}

output "llm_resource_id" {
  description = "Azure OpenAI account ARM id. Empty when no OpenAI capability resolved."
  value       = length(module.llm_azure_openai) > 0 ? module.llm_azure_openai[0].resource_id : ""
}

output "llm_deployments" {
  description = "Map of OpenAI capability name -> deployment name. Empty when none resolved."
  value       = length(module.llm_azure_openai) > 0 ? module.llm_azure_openai[0].deployments : {}
}

output "llm_capacity_units" {
  description = "Map of capability name -> provisioned capacity units (thousand TPM)."
  value       = length(module.llm_azure_openai) > 0 ? module.llm_azure_openai[0].capacity_units : {}
}

output "foundry_web_search_project_endpoint" {
  description = "Foundry project endpoint. Empty when deployment-owned web search is disabled."
  value       = local.foundry_web_search_enabled ? module.foundry_web_search[0].project_endpoint : ""
}

output "foundry_web_search_agent_name" {
  description = "Foundry prompt-agent name. Empty when deployment-owned web search is disabled."
  value       = local.foundry_web_search_enabled ? module.foundry_web_search[0].agent_name : ""
}

output "foundry_web_search_model_deployment" {
  description = "Foundry model deployment. Empty when deployment-owned web search is disabled."
  value       = local.foundry_web_search_enabled ? module.foundry_web_search[0].model_deployment_name : ""
}

output "model_apim_gateway_endpoint" {
  description = "Optional OpenAI-compatible APIM endpoint. Null when the existing-APIM integration is disabled."
  value       = try(module.model_apim_gateway[0].gateway_endpoint, null)
}

output "monitoring_action_group_id" {
  description = "Action group id for Azure Monitor alerts (null when enable_monitoring = false)."
  value       = var.enable_monitoring ? module.monitoring[0].action_group_id : null
}

output "console_default_hostname" {
  description = "Operator console Static Web App default hostname (e.g. `<name>.azurestaticapps.net`). Empty string when enable_console = false. Use as the origin for MSAL redirect URIs and as the target for the console/dist/ upload."
  value       = length(module.console) > 0 ? module.console[0].default_hostname : ""
}

output "console_static_web_app_id" {
  description = "Operator console Static Web App resource id (empty string when enable_console = false). Used to fetch the deployment token for the console/dist/ upload."
  value       = length(module.console) > 0 ? module.console[0].static_web_app_id : ""
}

output "design_mocks_default_hostname" {
  description = "Design-mocks Static Web App default hostname. Empty string when enable_design_mocks = false."
  value       = length(module.design_mocks) > 0 ? module.design_mocks[0].default_hostname : ""
}

output "design_mocks_static_web_app_id" {
  description = "Design-mocks Static Web App resource id. Empty string when enable_design_mocks = false."
  value       = length(module.design_mocks) > 0 ? module.design_mocks[0].static_web_app_id : ""
}

output "operator_api_fqdn" {
  description = "Console Operator API Container App ingress FQDN (empty string when enable_operator_api = false). Wire into the console build as VITE_OPERATOR_API_BASE_URL=https://<fqdn>."
  value       = length(module.operator_api) > 0 ? module.operator_api[0].fqdn : ""
}

output "operator_api_name" {
  description = "Console Operator API Container App resource name."
  value       = length(module.operator_api) > 0 ? module.operator_api[0].name : ""
}

output "operator_api_migrate_job_name" {
  description = "Schema-migration Container Apps Job name (empty string when enable_operator_api = false). Start it after apply to run `alembic upgrade head`."
  value       = length(module.operator_api) > 0 ? module.operator_api[0].migrate_job_name : ""
}

output "operator_api_catalog_job_name" {
  description = "Authoritative catalog materialization Container Apps Job name (empty string when enable_operator_api = false)."
  value       = length(module.operator_api) > 0 ? module.operator_api[0].catalog_job_name : ""
}

output "operator_channel_edge_identity" {
  description = "Dedicated non-executor channel-edge identity values for the operator-service deployment context."
  value = var.enable_operator_channel_edge ? {
    resource_id  = module.operator_channel_edge_identity[0].resource_id
    client_id    = module.operator_channel_edge_identity[0].client_id
    principal_id = module.operator_channel_edge_identity[0].principal_id
  } : null
}

output "document_storage_account_name" {
  description = "ADLS Gen2 document storage account name (empty when ingestion is disabled)."
  value       = length(module.document_storage) > 0 ? module.document_storage[0].name : ""
}

output "document_storage_binding" {
  description = "Document storage values consumed by separately stateful AKS workloads."
  value = var.enable_document_ingestion ? {
    account_name        = module.document_storage[0].name
    account_url         = module.document_storage[0].primary_dfs_endpoint
    source_file_system  = module.document_storage[0].source_file_system
    derived_file_system = module.document_storage[0].derived_file_system
  } : null
}

output "document_event_topics" {
  description = "Document ingestion Event Hub entities consumed by separately stateful AKS workloads."
  value = {
    pipeline_stages  = local.event_auxiliary_topics[1]
    pantheon_objects = local.semantic_turn_physical_topic
  }
}

output "document_intelligence_name" {
  description = "Terraform-owned Azure AI Document Intelligence account name. Empty when disabled."
  value       = local.document_intelligence_name
}

output "document_intelligence_endpoint" {
  description = "Terraform-owned Azure AI Document Intelligence endpoint. Empty when disabled."
  value       = local.document_intelligence_endpoint
}

output "document_ocr_endpoint" {
  description = "Effective Azure Document Intelligence endpoint for the selected binding. Empty when no Azure binding exists."
  value       = local.document_ocr_effective_endpoint
}

output "document_intelligence_resource_id" {
  description = "Terraform-owned Azure AI Document Intelligence account ARM id. Empty when disabled."
  value       = local.document_intelligence_resource_id
}

output "document_intelligence_private_endpoint_id" {
  description = "Document Intelligence private endpoint id. Empty when private networking or Terraform ownership is disabled."
  value       = local.document_intelligence_private_endpoint_id
}

output "document_ocr_provider" {
  description = "Effective document OCR provider configured for the ingestion worker."
  value       = var.document_ocr_provider
}

output "case_history_storage_account_name" {
  description = "Private versioned case-history storage account name."
  value       = length(module.case_history_storage) > 0 ? module.case_history_storage[0].name : ""
}

output "case_history_container_url" {
  description = "Private Blob container URL consumed by the core case-history adapter."
  value       = length(module.case_history_storage) > 0 ? module.case_history_storage[0].container_url : ""
}

output "operational_history_storage_account_name" {
  description = "Private versioned operational-history storage account name, or empty when disabled."
  value       = length(module.operational_history_storage) > 0 ? module.operational_history_storage[0].name : ""
}

output "operational_history_container_url" {
  description = "Private Blob container URL consumed by the operational-history lifecycle Job."
  value       = length(module.operational_history_storage) > 0 ? module.operational_history_storage[0].container_url : ""
}

output "decision_evidence_storage_account_name" {
  description = "Private immutable decision-evidence storage account name."
  value       = length(module.decision_evidence_storage) > 0 ? module.decision_evidence_storage[0].name : ""
}

output "decision_evidence_container_url" {
  description = "Private immutable decision-evidence container URL consumed by Core."
  value       = length(module.decision_evidence_storage) > 0 ? module.decision_evidence_storage[0].container_url : ""
}

output "rule_catalog_snapshot_storage_account_name" {
  description = "Private versioned rule-catalog collector snapshot storage account name."
  value = (
    length(module.rule_catalog_snapshot_storage) > 0 ? module.rule_catalog_snapshot_storage[0].name : ""
  )
}

output "rule_catalog_snapshot_container_url" {
  description = "Private Blob container URL consumed by the rule-watcher job's durable snapshot mirror."
  value = (
    length(module.rule_catalog_snapshot_storage) > 0
    ? module.rule_catalog_snapshot_storage[0].container_url
    : ""
  )
}

output "document_storage_dfs_endpoint" {
  description = "Private ADLS Gen2 DFS endpoint consumed by the ingestion gateway."
  value       = length(module.document_storage) > 0 ? module.document_storage[0].primary_dfs_endpoint : ""
}

output "document_ocr_effective_binding_mode" {
  description = "Resolved OCR binding mode: disabled, external, or terraform-owned."
  value       = local.document_ocr_effective_binding_mode
}

output "document_ocr_effective_endpoint" {
  description = "Resolved OCR endpoint delivered to the ingestion worker. Empty when OCR is disabled."
  value       = local.document_ocr_effective_endpoint
}

output "document_ocr_effective_resource_id" {
  description = "Resolved OCR resource id used for ingestion RBAC. Empty when OCR is disabled."
  value       = local.document_ocr_effective_resource_id
}

output "ingestion_gateway_fqdn" {
  description = "Production ingestion gateway FQDN for VITE_INGESTION_API_BASE_URL."
  value       = length(module.ingestion_gateway) > 0 ? module.ingestion_gateway[0].fqdn : ""
}

output "ingestion_gateway_name" {
  description = "Production ingestion gateway Container App resource name."
  value       = length(module.ingestion_gateway) > 0 ? module.ingestion_gateway[0].name : ""
}

output "ingestion_worker_name" {
  description = "Internal ingestion worker Container App resource name; empty in co-host rollback mode."
  value       = length(module.ingestion_gateway) > 0 ? module.ingestion_gateway[0].worker_name : ""
}

output "ingestion_migrate_job_name" {
  description = "Ingestion schema migration job name."
  value       = length(module.ingestion_gateway) > 0 ? module.ingestion_gateway[0].migrate_job_name : ""
}

output "ingestion_identity_principal_id" {
  description = "Dedicated document-ingestion API Managed Identity object id."
  value       = length(module.ingestion_identity) > 0 ? module.ingestion_identity[0].principal_id : ""
}

output "ingestion_worker_identity_principal_id" {
  description = "Dedicated document-ingestion worker Managed Identity object id; empty in co-host rollback mode."
  value       = length(module.ingestion_worker_identity) > 0 ? module.ingestion_worker_identity[0].principal_id : ""
}

output "ingestion_migration_identity_principal_id" {
  description = "Dedicated document-ingestion migration Managed Identity object id."
  value       = length(module.ingestion_migration_identity) > 0 ? module.ingestion_migration_identity[0].principal_id : ""
}

locals {
  ingestion_executor_authority_role_names = toset([
    "Azure Event Hubs Data Owner",
  ])
  ingestion_api_principal_id       = try(module.ingestion_identity[0].principal_id, "")
  ingestion_worker_principal_id    = try(module.ingestion_worker_identity[0].principal_id, "")
  ingestion_migration_principal_id = try(module.ingestion_migration_identity[0].principal_id, "")
  ingestion_api_role_ceiling = !var.enable_document_ingestion ? [] : concat(
    [
      {
        role_name = azurerm_role_assignment.ingestion_acr_pull[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_acr_pull[0].scope
      },
      {
        role_name = azurerm_role_assignment.ingestion_eventhubs_sender[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_eventhubs_sender[0].scope
      },
      {
        role_name = azurerm_role_assignment.ingestion_document_data[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_document_data[0].scope
      },
    ],
    local.openai_enabled ? [
      {
        role_name = "Cognitive Services OpenAI User"
        scope     = module.llm_azure_openai[0].resource_id
      },
    ] : [],
    var.ingestion_cohost_worker ? [
      {
        role_name = azurerm_role_assignment.ingestion_eventhubs_receiver[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_eventhubs_receiver[0].scope
      },
      {
        role_name = azurerm_role_assignment.ingestion_kv_secrets_user[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_kv_secrets_user[0].scope
      },
      ] : [
      {
        role_name = azurerm_role_assignment.ingestion_api_kv_secrets_user[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_api_kv_secrets_user[0].scope
      },
    ],
    var.ingestion_cohost_worker && local.document_ocr_binding_enabled ? [
      {
        role_name = azurerm_role_assignment.ingestion_ocr_user[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_ocr_user[0].scope
      },
    ] : [],
  )
  ingestion_worker_role_ceiling = !var.enable_document_ingestion || var.ingestion_cohost_worker ? [] : concat(
    [
      {
        role_name = azurerm_role_assignment.ingestion_worker_acr_pull[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_worker_acr_pull[0].scope
      },
      {
        role_name = azurerm_role_assignment.ingestion_worker_eventhubs_sender[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_worker_eventhubs_sender[0].scope
      },
      {
        role_name = azurerm_role_assignment.ingestion_worker_pantheon_receiver[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_worker_pantheon_receiver[0].scope
      },
      {
        role_name = azurerm_role_assignment.ingestion_worker_kv_secrets_user[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_worker_kv_secrets_user[0].scope
      },
      {
        role_name = azurerm_role_assignment.ingestion_worker_document_data[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_worker_document_data[0].scope
      },
    ],
    local.openai_enabled ? [
      {
        role_name = "Cognitive Services OpenAI User"
        scope     = module.llm_azure_openai[0].resource_id
      },
    ] : [],
    local.document_ocr_binding_enabled ? [
      {
        role_name = azurerm_role_assignment.ingestion_ocr_user[0].role_definition_name
        scope     = azurerm_role_assignment.ingestion_ocr_user[0].scope
      },
    ] : [],
  )
  ingestion_migration_role_ceiling = !var.enable_document_ingestion ? [] : [
    {
      role_name = azurerm_role_assignment.ingestion_migration_acr_pull[0].role_definition_name
      scope     = azurerm_role_assignment.ingestion_migration_acr_pull[0].scope
    },
    {
      role_name = azurerm_role_assignment.ingestion_migration_kv_secrets_user[0].role_definition_name
      scope     = azurerm_role_assignment.ingestion_migration_kv_secrets_user[0].scope
    },
  ]
  ingestion_runtime_role_names = toset([
    for assignment in concat(
      local.ingestion_api_role_ceiling,
      local.ingestion_worker_role_ceiling,
      local.ingestion_migration_role_ceiling,
    ) : assignment.role_name
  ])
}

output "ingestion_effective_access_evidence" {
  description = "Static expected-access contract for ingestion identities; use the read-only evidence gate to compare it with live Azure RBAC and PostgreSQL roles."
  sensitive   = true
  value = {
    contract_version = "1.0"
    evidence_class   = "terraform-static"
    enabled          = var.enable_document_ingestion
    topology         = var.ingestion_cohost_worker ? "cohost" : "split"
    executor = {
      principal_id         = module.identity.principal_id
      authority_role_names = sort(tolist(local.ingestion_executor_authority_role_names))
    }
    identities = {
      api = {
        present                   = var.enable_document_ingestion
        principal_id              = local.ingestion_api_principal_id
        database_role             = var.ingestion_cohost_worker ? "fdai_ingestion_cohost" : "fdai_ingestion_api"
        expected_role_assignments = local.ingestion_api_role_ceiling
      }
      worker = {
        present                   = var.enable_document_ingestion && !var.ingestion_cohost_worker
        principal_id              = local.ingestion_worker_principal_id
        database_role             = "fdai_ingestion_worker"
        expected_role_assignments = local.ingestion_worker_role_ceiling
      }
      migration = {
        present                   = var.enable_document_ingestion
        principal_id              = local.ingestion_migration_principal_id
        database_role             = var.postgres_admin_login
        expected_role_assignments = local.ingestion_migration_role_ceiling
      }
    }
    checks = {
      identities_distinct_from_executor = var.enable_document_ingestion && (
        local.ingestion_api_principal_id != module.identity.principal_id &&
        local.ingestion_migration_principal_id != module.identity.principal_id &&
        (
          var.ingestion_cohost_worker ||
          local.ingestion_worker_principal_id != module.identity.principal_id
        )
      )
      runtime_identities_are_distinct = var.enable_document_ingestion && (
        local.ingestion_api_principal_id != local.ingestion_migration_principal_id &&
        (
          var.ingestion_cohost_worker ||
          (
            local.ingestion_worker_principal_id != local.ingestion_api_principal_id &&
            local.ingestion_worker_principal_id != local.ingestion_migration_principal_id
          )
        )
      )
      executor_authority_role_overlap = sort(tolist(setintersection(
        local.ingestion_runtime_role_names,
        local.ingestion_executor_authority_role_names,
      )))
    }
    cohost_rollback = {
      flag                              = "ingestion_cohost_worker"
      api_database_role                 = "fdai_ingestion_cohost"
      adls_owner                        = "api"
      eventhubs_receive_owner           = "api"
      worker_identity_present           = false
      migration_identity_preserved      = true
      executor_identity_preserved       = true
      independent_worker_restore_target = "split"
    }
    live_evidence_required = [
      "Azure effective role assignments including inherited scopes",
      "PostgreSQL role existence and non-privileged runtime attributes",
    ]
  }
}

output "arg_uami_pool" {
  description = "Opt-in Hub ARG UAMI pool handles for multi-subscription 5-second delta collection. Null while disabled."
  value = var.enable_arg_uami_pool ? {
    hub_subscription_id       = data.azurerm_client_config.current.subscription_id
    uami_count                = var.arg_uami_pool_count
    uami_client_ids           = module.arg_uami_pool[0].uami_client_ids
    uami_client_ids_csv       = join(",", module.arg_uami_pool[0].uami_client_ids)
    target_subscription_count = length(var.arg_uami_target_subscription_scopes)
    uami_pool                 = module.arg_uami_pool[0].uami_pool
  } : null
}

output "mandatory_35_monitoring" {
  description = "Summary handles for the opt-in mandatory monitoring baseline. Null when disabled."
  value = var.enable_mandatory_35_monitoring && var.enable_monitoring ? {
    security_critical_action_group_id = module.monitoring[0].security_critical_action_group_id
    security_medium_action_group_id   = module.monitoring[0].security_medium_action_group_id
    fdai_webhook_only_configured      = module.monitoring[0].fdai_webhook_only_configured
    alert_intake_modes                = module.monitoring[0].alert_intake_modes
    activity_log_alert_count          = module.mandatory_activity_log_alerts[0].alert_rule_count
    scheduled_query_rule_count        = length(module.mandatory_scheduled_queries[0].scheduled_query_rule_ids)
    scheduled_query_workspace_count   = module.mandatory_scheduled_queries[0].scheduled_query_workspace_count
    mandatory_workspace_keys          = concat(["primary"], [for ws in var.mandatory_log_analytics_workspaces : ws.key])
    cost_containment_runbook_id       = try(module.cost_spike_containment_runbook[0].containment_runbook_id, "")
    defender_enabled_plans            = try(module.mandatory_defender_for_cloud[0].enabled_standard_plans, [])
    defender_pending_cost_review      = try(module.mandatory_defender_for_cloud[0].pending_cost_review_mandatory_plans, ["AppServices", "AI"])
    policy_enforcement_mode           = var.enable_mandatory_azure_policy_baseline ? var.mandatory_policy_enforcement_mode : "disabled"
  } : null
}

output "mandatory_monitoring_core_service_config" {
  description = "Ready-to-wire mandatory_monitoring input object for the standalone infra/services/core-control-plane service stack (P4-04 / P5-08)."
  value = {
    enabled                  = var.enable_mandatory_35_monitoring
    scheduler_enabled        = var.enable_mandatory_35_monitoring && var.mandatory_scheduler_enabled
    kudu_probe_enabled       = false
    webhook_token_secret_id  = var.mandatory_webhook_token_secret_id
    policy_json              = local.mandatory_monitoring_policy_json
    workspace_ids            = var.enable_mandatory_35_monitoring ? local.mandatory_workspace_customer_ids : []
    la_group_size            = var.mandatory_la_workspace_group_size
    alert_eventhub_bootstrap = local.mandatory_alert_eventhub_enabled ? module.event_bus_auxiliary.kafka_bootstrap : ""
    alert_eventhub_topic     = local.mandatory_alert_topic
  }
}

output "mandatory_35_monitoring_readiness_warnings" {
  description = "Explicit operator warnings listing every policy, opt-in toggle, missing allowlist, or external Azure prerequisite that may keep one or more mandatory controls inactive or partial."
  value = compact([
    !var.enable_mandatory_35_monitoring ? "BLOCKER [all]: enable_mandatory_35_monitoring=false (mandatory monitoring IaC baseline is not provisioned)." : "",
    var.enable_mandatory_35_monitoring && !var.enable_monitoring ? "BLOCKER [all]: enable_monitoring=false prevents Action Groups, Activity Log alerts, Scheduled Queries, and EX-06 Runbook from provisioning." : "",
    var.enable_mandatory_35_monitoring && var.enable_monitoring && nonsensitive(var.alert_webhook_url == "") && !local.mandatory_alert_eventhub_enabled ? "WARNING [al-01..30/al-32]: no FDAI alert intake is configured (enable_mandatory_alert_eventhub_intake=false and alert_webhook_url is empty); contextual High alerts go unfiltered to the primary Action Group." : "",
    local.mandatory_alert_eventhub_enabled && !var.mandatory_alert_eventhub_verified ? "EXTERNAL_PREREQ [al-01..30/al-32]: Event Hub delivery to '${local.mandatory_alert_topic}' is not proven by terraform apply. Run the Action Group Test on the intake group and confirm the receipt in FDAI, then set mandatory_alert_eventhub_verified=true. Until then contextual High alerts also go unfiltered to the primary Action Group." : "",
    var.enable_mandatory_35_monitoring && nonsensitive(var.alert_webhook_url != "") && var.mandatory_webhook_token_secret_id == "" && var.mandatory_webhook_aad_object_id == "" ? "WARNING [al-01..30/al-32/ex-03]: Neither mandatory_webhook_token_secret_id (?code= shared secret) nor mandatory_webhook_aad_object_id (Azure Monitor aad_auth) is configured for alert_webhook_url; wire mandatory_monitoring_core_service_config into infra/services/core-control-plane or configure Entra JWT auth." : "",
    var.enable_mandatory_35_monitoring && nonsensitive(var.teams_webhook_url == "") ? "WARNING [ex-05]: teams_webhook_url is empty; Teams real-time notification channel is inactive." : "",
    var.enable_mandatory_35_monitoring && nonsensitive(length(var.security_sms_receivers) == 0) ? "WARNING [ex-05]: security_sms_receivers is empty; High-priority SMS paging is inactive." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_cicd_caller_allowlist) == 0 ? "WARNING [al-01/al-23/al-25/al-26/al-28/pq-02/pq-03/ex-03]: mandatory_cicd_caller_allowlist is empty; routine CI/CD deployments may trigger false positives." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_allowed_key_callers) == 0 ? "WARNING [al-02/al-03/al-04/al-19/al-21/al-29]: mandatory_allowed_key_callers is empty; legitimate key/config reads will alert until allowlisted." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_allowed_rbac_callers) == 0 ? "WARNING [al-06]: mandatory_allowed_rbac_callers is empty; daytime authorized RBAC assignments will alert until allowlisted." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_approved_aoai_model_max_capacity) == 0 ? "WARNING [al-20]: mandatory_approved_aoai_model_max_capacity is empty; every AOAI model deployment will trigger AL-20." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_allowed_disk_export_callers) == 0 ? "WARNING [al-22]: mandatory_allowed_disk_export_callers is empty; legitimate backup or migration disk exports will alert until allowlisted." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_approved_high_cost_compute_callers) == 0 ? "WARNING [al-31]: mandatory_approved_high_cost_compute_callers is empty; every high-cost compute deployment will alert until allowlisted." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_break_glass_upns) == 0 ? "INFO [ex-02]: mandatory_break_glass_upns is empty; emergency Break-Glass login isolation is inactive." : "",
    var.enable_mandatory_35_monitoring && !var.enable_mandatory_defender_baseline ? "WARNING [ex-11]: enable_mandatory_defender_baseline=false; Defender for Cloud Standard plans are not managed by IaC." : "",
    var.enable_mandatory_35_monitoring && var.enable_mandatory_defender_baseline && !var.enable_defender_appservices_plan ? "WARNING [ex-11]: enable_defender_appservices_plan=false (pending per-instance cost review); Defender for App Service native alerts are inactive." : "",
    var.enable_mandatory_35_monitoring && var.enable_mandatory_defender_baseline && !var.enable_defender_ai_plan ? "WARNING [ex-11]: enable_defender_ai_plan=false (pending consumption cost review); Defender for AI Services native alerts are inactive." : "",
    var.enable_mandatory_35_monitoring && var.enable_mandatory_defender_baseline && !var.enable_defender_alert_export ? "WARNING [ex-11]: enable_defender_alert_export=false; Defender SecurityAlert Continuous Export to Log Analytics is inactive." : "",
    var.enable_mandatory_35_monitoring && !var.enable_mandatory_cost_runbook_rbac ? "WARNING [ex-06]: enable_mandatory_cost_runbook_rbac=false; EX-06 containment runbook stays in DryRun/unprivileged mode until Custom RBAC is enabled." : "",
    var.enable_mandatory_35_monitoring && var.enable_mandatory_cost_containment_runbook && !var.enable_private_networking ? "WARNING [ex-06]: EX-06 Automation Account enforces public_network_access_enabled=false while enable_private_networking=false; attach a Private Endpoint (Webhook/DSCAndHybridWorker + privatelink.azure-automation.net DNS) or Hybrid Worker before live runbook invocation." : "",
    var.enable_mandatory_35_monitoring && var.enable_mandatory_cost_containment_runbook && !local.openai_enabled && length(var.mandatory_monitored_aoai_resource_ids) == 0 && length(var.mandatory_monitored_app_service_plan_ids) == 0 ? "WARNING [ex-06]: No AOAI accounts or App Service Plans are wired to EX-06 short-term usage metric alerts (only Log Analytics daily ingestion spike is active)." : "",
    var.enable_mandatory_35_monitoring && !var.enable_mandatory_subscription_budget ? "INFO [ex-06]: enable_mandatory_subscription_budget=false; subscription budget alerts (50/80/100% Forecasted + 100% Actual) are not provisioned (usage metrics still active if targets supplied)." : "",
    var.enable_mandatory_35_monitoring && !var.enable_mandatory_azure_policy_baseline ? "WARNING [al-08/al-10/al-18/pq-01/ex-09/ex-10]: enable_mandatory_azure_policy_baseline=false; DINE diagnostic policies and preventive guardrails are not assigned." : "",
    var.enable_mandatory_35_monitoring && var.enable_mandatory_azure_policy_baseline && var.mandatory_policy_enforcement_mode == "Audit" ? "INFO [al-08/al-10/al-18/ex-04]: mandatory_policy_enforcement_mode='Audit' records drift only; switch to 'Deny' after soak (note: Deny on GuardWebAppVnetRouteAll blocks non-VNet-integrated sites)." : "",
    "EXTERNAL_PREREQ [al-01..30/al-32]: Azure enforces a hard, non-increasable quota of 100 Activity Log Alert rules per subscription; the mandatory monitoring baseline deploys ${local.mandatory_activity_log_rule_count} rules (plus 1 EX-06 autoscale scale-out alert when the cost-spike runbook module is enabled), so check that `az monitor activity-log alert list --subscription <sub_id> --query \"length(@)\"` is at most ${99 - local.mandatory_activity_log_rule_count} before the first apply (the Activity Log Alert DINE policy deploys the same rules into every other subscription in scope). Upgrades from the one-rule-per-operation baseline create the grouped rules under new names: until the 58 old rules are gone both sets count, and in the other subscriptions the policy never deletes the old rules, so delete rules with an outdated fdai_rules_digest tag there.",
    var.enable_mandatory_35_monitoring && var.enable_mandatory_azure_policy_baseline && !var.mandatory_enforce_hard_deny_guardrails ? "INFO [al-10]: mandatory_enforce_hard_deny_guardrails=false was explicitly set: the public IP / Storage shared key / publicNetworkAccess / Key Vault purge-protection Deny guardrails run in DoNotEnforce mode (compliance only) instead of blocking." : "",
    var.enable_mandatory_35_monitoring && !var.mandatory_native_unfiltered_al17_al18_to_critical ? "INFO [al-17/al-18]: unfiltered native AL-17/AL-18 alerts route to the medium Action Group; only the filtered KQL rules (pricingTier == Free / allow == true) page critical." : "",
    "EXTERNAL_PREREQ [al-12]: Microsoft.Authorization/elevateAccess/action is written only to the tenant-level (root \"/\") directory Activity Log, never to subscription Activity Logs; configure a tenant-scope Activity Log diagnostic setting (requires elevated Global Administrator access) exporting to the central Log Analytics workspace so the native AL-12 alert and the al-12-elevate-access-audit KQL rule can observe it.",
    "EXTERNAL_PREREQ [al-12/ex-01/ex-02/ex-07/ex-08/ex-13/ex-14/ex-15]: Tenant-level Entra ID Diagnostic Settings (SigninLogs, AuditLogs incl. root ElevateAccess, NonInteractive, SP/MI logs) and Entra ID P2 (AADUserRiskEvents) cannot be deployed at subscription scope and must be verified manually.",
    "EXTERNAL_PREREQ [pq-01/pq-03/ex-09/ex-10]: After terraform apply, run Azure Policy Remediation Tasks for all 6 fdai-mon-baseline DINE policies (Activity Log, App Service, App Service Slots, Function Apps, Key Vault, AOAI) to attach diagnostics to pre-existing resources.",
    var.enable_mandatory_35_monitoring && var.enable_mandatory_azure_policy_baseline && var.enable_mandatory_activity_log_alert_dine && var.enable_monitoring ? "EXTERNAL_PREREQ [al-01..30/al-32]: The DineMandatoryActivityLogAlerts policy deploys into an existing resource group (mandatory_dine_alert_resource_group_name, default this deployment's resource group name) that must exist in every target subscription; run a Remediation Task for pre-existing subscriptions." : "",
    var.enable_mandatory_35_monitoring ? "EXTERNAL_PREREQ [pq-01..03/ex-01..15]: Mandatory Scheduled Query Rules are created once per Log Analytics workspace: ${try(module.mandatory_scheduled_queries[0].scheduled_query_rule_count_per_workspace, 22)} x ${local.mandatory_workspace_count} workspace(s) = ${try(module.mandatory_scheduled_queries[0].scheduled_query_rule_count_per_workspace, 22) * local.mandatory_workspace_count} log search alert rules in this subscription (Azure limits: 5,000 active log search alert rules per subscription and 1,000 per resource; see https://learn.microsoft.com/azure/azure-monitor/fundamentals/service-limits)." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_log_analytics_workspaces) == 0 ? "INFO [all]: mandatory_log_analytics_workspaces is empty, so only the FDAI primary workspace is monitored; list every existing customer central workspace that already receives subscription Activity Log / diagnostics (read in place, no data copy) so the observer and per-workspace rules cover all subscriptions." : "",
    var.enable_mandatory_35_monitoring && length(var.mandatory_log_analytics_workspaces) > 0 && !var.mandatory_assign_workspace_reader ? "EXTERNAL_PREREQ [all]: mandatory_assign_workspace_reader=false; grant the core control plane managed identity Log Analytics Reader on every workspace in mandatory_log_analytics_workspaces, or the observer reports activity_log_workspace_unreadable and abstains for those subscriptions." : "",
    var.enable_mandatory_35_monitoring ? "EXTERNAL_PREREQ [all]: The weekly Activity Log coverage check reads Microsoft.Insights/diagnosticSettings on every monitored subscription; grant the core control plane managed identity Reader or Monitoring Reader on those subscriptions (FDAI does not assign it), otherwise they are reported as subscriptions_unreadable." : "",
    "EXTERNAL_PREREQ [pq-01/ex-03/ex-08/ex-09/ex-10]: Azure Monitor Scheduled Query Rules v2 enforce a P2D (48h) max lookback; full 14-day baselines and >48h stopped-app tracking require FDAI Control Plane PostgreSQL observer (/evaluate + mandatory_monitoring_core_service_config wired into infra/services/core-control-plane) or Microsoft Sentinel (P14D).",
    "EXTERNAL_PREREQ [ex-04]: Ensure Azure Firewall diagnostics and/or VNet Flow Logs (Traffic Analytics -> NTANetAnalytics) are enabled in the Log Analytics workspace.",
  ])
}
