# Plan-level evidence for independent ingestion API, worker, and migration roles.
# All values are synthetic; mock providers perform no Azure operations.

mock_provider "azapi" {}
mock_provider "azurerm" {}
mock_provider "archive" {}

override_data {
  target = data.azurerm_client_config.current
  values = {
    subscription_id = "00000000-0000-0000-0000-000000000000"
    tenant_id       = "00000000-0000-0000-0000-000000000000"
    object_id       = "00000000-0000-0000-0000-000000000001"
  }
}

override_module {
  target = module.identity
  outputs = {
    resource_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-executor"
    client_id    = "executor-client"
    principal_id = "executor-principal"
  }
}

override_module {
  target = module.ingestion_identity
  outputs = {
    resource_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-ingestion"
    client_id    = "api-client"
    principal_id = "api-principal"
  }
}

override_module {
  target = module.ingestion_worker_identity
  outputs = {
    resource_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-ingestion-worker"
    client_id    = "worker-client"
    principal_id = "worker-principal"
  }
}

override_module {
  target = module.ingestion_migration_identity
  outputs = {
    resource_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-ingestion-migration"
    client_id    = "migration-client"
    principal_id = "migration-principal"
  }
}

override_module {
  target = module.document_storage
  outputs = {
    id                    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.Storage/storageAccounts/stfdaidoc"
    name                  = "stfdaidoc"
    primary_dfs_endpoint  = "https://stfdaidoc.dfs.example.com/"
    primary_blob_endpoint = "https://stfdaidoc.blob.example.com/"
    source_file_system    = "documents"
    derived_file_system   = "derived"
  }
}

override_module {
  target = module.llm_azure_openai
  outputs = {
    endpoint       = "https://oai-fdai.openai.azure.com/"
    resource_id    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/oai-fdai"
    deployments    = { "t1.embedding" = "embedding" }
    capacity_units = { "t1.embedding" = 10 }
  }
}

override_module {
  target = module.llm_foundry_partner
  outputs = {
    account_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/aif-fdai-models"
    project_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/aif-fdai-models/projects/proj-fdai-models"
    endpoint    = "https://aif-fdai-models.services.ai.azure.com/"
    deployments = { "t2.reasoner.secondary" = "t2.reasoner.secondary" }
  }
}

override_module {
  target = module.event_bus
  outputs = {
    namespace_id    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai"
    namespace_name  = "evhns-fdai"
    kafka_bootstrap = "evhns-fdai.servicebus.example.com:9093"
    topics = [
      "fdai.change.events",
      "fdai.dr.events",
      "fdai.finops.events",
      "fdai.pantheon.objects",
    ]
    topic_ids = {
      "fdai.change.events"    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.change.events"
      "fdai.dr.events"        = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.dr.events"
      "fdai.finops.events"    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.finops.events"
      "fdai.pantheon.objects" = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.pantheon.objects"
    }
    dlq_topics = [
      "fdai.change.events.dlq",
      "fdai.dr.events.dlq",
      "fdai.finops.events.dlq",
      "fdai.pantheon.objects.dlq",
    ]
    dlq_topic_ids = {
      "fdai.change.events.dlq"    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.change.events.dlq"
      "fdai.dr.events.dlq"        = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.dr.events.dlq"
      "fdai.finops.events.dlq"    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.finops.events.dlq"
      "fdai.pantheon.objects.dlq" = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.pantheon.objects.dlq"
    }
    auxiliary_topic_ids = {
      "fdai.hil.decisions"   = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.hil.decisions"
      "fdai.pipeline.stages" = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.pipeline.stages"
    }
    all_topic_ids = {
      "fdai.change.events"        = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.change.events"
      "fdai.dr.events"            = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.dr.events"
      "fdai.finops.events"        = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.finops.events"
      "fdai.pantheon.objects"     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.pantheon.objects"
      "fdai.change.events.dlq"    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.change.events.dlq"
      "fdai.dr.events.dlq"        = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.dr.events.dlq"
      "fdai.finops.events.dlq"    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.finops.events.dlq"
      "fdai.pantheon.objects.dlq" = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.pantheon.objects.dlq"
      "fdai.hil.decisions"        = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.hil.decisions"
      "fdai.pipeline.stages"      = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai/eventhubs/fdai.pipeline.stages"
    }
  }
}

override_module {
  target = module.event_bus_auxiliary
  outputs = {
    namespace_id    = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops"
    namespace_name  = "evhns-fdai-ops"
    kafka_bootstrap = "evhns-fdai-ops.servicebus.example.com:9093"
    topics          = ["fdai.control.canary", "runtime.startup.probe"]
    topic_ids = {
      "fdai.control.canary"   = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/fdai.control.canary"
      "runtime.startup.probe" = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/runtime.startup.probe"
    }
    dlq_topics = [
      "fdai.control.canary.dlq",
      "runtime.startup.probe.dlq",
    ]
    dlq_topic_ids = {
      "fdai.control.canary.dlq"   = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/fdai.control.canary.dlq"
      "runtime.startup.probe.dlq" = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/runtime.startup.probe.dlq"
    }
    auxiliary_topic_ids = {
      "fdai.inventory.raw" = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/fdai.inventory.raw"
    }
    all_topic_ids = {
      "fdai.control.canary"       = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/fdai.control.canary"
      "runtime.startup.probe"     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/runtime.startup.probe"
      "fdai.control.canary.dlq"   = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/fdai.control.canary.dlq"
      "runtime.startup.probe.dlq" = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/runtime.startup.probe.dlq"
      "fdai.inventory.raw"        = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.EventHub/namespaces/evhns-fdai-ops/eventhubs/fdai.inventory.raw"
    }
  }
}

override_module {
  target = module.document_intelligence
  outputs = {
    name                  = "di-fdai"
    endpoint              = "https://di-fdai.cognitiveservices.azure.com/"
    resource_id           = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/di-fdai"
    diagnostic_setting_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.Insights/diagnosticSettings/diag-di-fdai"
  }
}

override_module {
  target = module.document_intelligence_private_endpoint
  outputs = {
    private_endpoint_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.Network/privateEndpoints/pep-di-fdai"
    private_dns_zone_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.Network/privateDnsZones/privatelink.cognitiveservices.azure.com"
    private_ip_address  = "10.60.0.10"
  }
}

variables {
  region                         = "koreacentral"
  deploy_runner_principal_id     = "00000000-0000-0000-0000-000000000001"
  tenant_id                      = "00000000-0000-0000-0000-000000000000"
  postgres_admin_login           = "fdaiadmin"
  postgres_admin_password        = "terraform-test-placeholder-value"
  core_image                     = "mcr.microsoft.com/example/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
  enable_document_ingestion      = true
  enable_llm                     = true
  operator_api_audience          = "00000000-0000-0000-0000-000000000000"
  rbac_readers_group_id          = "00000000-0000-0000-0000-000000000000"
  rbac_contributors_group_id     = "00000000-0000-0000-0000-000000000000"
  rbac_approvers_group_id        = "00000000-0000-0000-0000-000000000000"
  rbac_owners_group_id           = "00000000-0000-0000-0000-000000000000"
  rbac_break_glass_group_id      = "00000000-0000-0000-0000-000000000000"
  ingestion_cors_allow_origins   = "https://console.example.com"
  ingestion_embedding_capability = "t1.embedding"
  resolved_capabilities = [{
    name         = "t1.embedding"
    family       = "text-embedding-3-small"
    version      = "1"
    sku          = "Standard"
    capacity_tpm = 10000
  }]
}

run "split_roles_are_independent_by_default" {
  command = plan

  variables {
    ingestion_worker_min_replicas = 1
    ingestion_worker_max_replicas = 2
    ingestion_worker_cpu          = 2
    ingestion_worker_memory       = "4Gi"
  }

  assert {
    condition = (
      length(output.llm_model_endpoints) == 1 &&
      output.llm_model_endpoints["azure-openai:oai-fdai"] ==
      "https://oai-fdai.openai.azure.com/"
    )
    error_message = "An OpenAI-only deployment must publish only its exact account endpoint."
  }

  assert {
    condition     = length(module.ingestion_worker_identity) == 1
    error_message = "split mode must provision a dedicated worker identity"
  }

  assert {
    condition     = module.ingestion_gateway[0].worker_name != ""
    error_message = "split mode must provision the internal worker Container App"
  }

  assert {
    condition = (
      module.ingestion_identity[0].principal_id != module.identity.principal_id &&
      module.ingestion_worker_identity[0].principal_id != module.identity.principal_id
    )
    error_message = "ingestion API and worker identities must remain distinct from Thor's executor"
  }

  assert {
    condition = (
      azurerm_role_assignment.ingestion_worker_pantheon_receiver[0].principal_id ==
      module.ingestion_worker_identity[0].principal_id
    )
    error_message = "Event Hubs receive must belong to the worker identity"
  }

  assert {
    condition = (
      azurerm_role_assignment.ingestion_eventhubs_sender[0].principal_id ==
      module.ingestion_identity[0].principal_id
    )
    error_message = "the API identity must retain send-only event publication"
  }

  assert {
    condition = (
      length(azurerm_role_assignment.ingestion_document_data) == 1 &&
      azurerm_role_assignment.ingestion_document_data[0].role_definition_name ==
      "Storage Blob Data Contributor" &&
      azurerm_role_assignment.ingestion_document_data[0].scope ==
      module.document_storage[0].id &&
      azurerm_role_assignment.ingestion_document_data[0].principal_id ==
      module.ingestion_identity[0].principal_id &&
      azurerm_role_assignment.ingestion_document_data[0].principal_id !=
      module.identity.principal_id
    )
    error_message = "the API must have exactly one account-scoped ADLS contributor role without executor spread"
  }

  assert {
    condition = (
      length(azurerm_role_assignment.ingestion_worker_document_data) == 1 &&
      azurerm_role_assignment.ingestion_worker_document_data[0].role_definition_name ==
      "Storage Blob Data Contributor" &&
      azurerm_role_assignment.ingestion_worker_document_data[0].scope ==
      module.document_storage[0].id &&
      azurerm_role_assignment.ingestion_worker_document_data[0].principal_id ==
      module.ingestion_worker_identity[0].principal_id &&
      azurerm_role_assignment.ingestion_worker_document_data[0].principal_id !=
      module.identity.principal_id
    )
    error_message = "the worker must have exactly one account-scoped ADLS contributor role without executor spread"
  }

  assert {
    condition = (
      azurerm_role_assignment.ingestion_migration_kv_secrets_user[0].principal_id ==
      module.ingestion_migration_identity[0].principal_id
    )
    error_message = "the administrator DSN must belong only to the migration identity"
  }

  assert {
    condition = (
      output.ingestion_effective_access_evidence.contract_version == "1.0" &&
      output.ingestion_effective_access_evidence.evidence_class == "terraform-static" &&
      output.ingestion_effective_access_evidence.enabled &&
      output.ingestion_effective_access_evidence.topology == "split"
    )
    error_message = "split mode must emit the versioned Terraform static-access evidence contract"
  }

  assert {
    condition = (
      output.ingestion_effective_access_evidence.checks.identities_distinct_from_executor &&
      output.ingestion_effective_access_evidence.checks.runtime_identities_are_distinct &&
      length(output.ingestion_effective_access_evidence.checks.executor_authority_role_overlap) == 0
    )
    error_message = "split ingestion identities must be mutually distinct and exclude executor authority roles"
  }

  assert {
    condition = (
      output.ingestion_effective_access_evidence.identities.api.database_role == "fdai_ingestion_api" &&
      output.ingestion_effective_access_evidence.identities.worker.database_role == "fdai_ingestion_worker" &&
      output.ingestion_effective_access_evidence.identities.migration.database_role == var.postgres_admin_login
    )
    error_message = "split evidence must name the API, worker, and migration database roles"
  }

  assert {
    condition = (
      length(output.ingestion_effective_access_evidence.identities.api.expected_role_assignments) == 5 &&
      toset([
        for assignment in output.ingestion_effective_access_evidence.identities.api.expected_role_assignments :
        assignment.role_name
        ]) == toset([
        "AcrPull",
        "Azure Event Hubs Data Sender",
        "Cognitive Services OpenAI User",
        "Key Vault Secrets User",
        "Storage Blob Data Contributor",
      ]) &&
      contains(
        output.ingestion_effective_access_evidence.identities.api.expected_role_assignments,
        {
          role_name = "Storage Blob Data Contributor"
          scope     = module.document_storage[0].id
        },
      ) &&
      contains(
        output.ingestion_effective_access_evidence.identities.api.expected_role_assignments,
        {
          role_name = "Azure Event Hubs Data Sender"
          scope     = module.event_bus.topic_ids["fdai.pantheon.objects"]
        },
      )
    )
    error_message = "the API role ceiling must be exact and retain account-scoped ADLS plus pantheon-topic Event Hubs send"
  }

  assert {
    condition = (
      length(output.ingestion_effective_access_evidence.identities.worker.expected_role_assignments) == 6 &&
      toset([
        for assignment in output.ingestion_effective_access_evidence.identities.worker.expected_role_assignments :
        assignment.role_name
        ]) == toset([
        "AcrPull",
        "Azure Event Hubs Data Receiver",
        "Azure Event Hubs Data Sender",
        "Cognitive Services OpenAI User",
        "Key Vault Secrets User",
        "Storage Blob Data Contributor",
      ]) &&
      contains(
        output.ingestion_effective_access_evidence.identities.worker.expected_role_assignments,
        {
          role_name = "Storage Blob Data Contributor"
          scope     = module.document_storage[0].id
        },
      ) &&
      contains(
        output.ingestion_effective_access_evidence.identities.worker.expected_role_assignments,
        {
          role_name = "Azure Event Hubs Data Receiver"
          scope     = module.event_bus.topic_ids["fdai.pantheon.objects"]
        },
      ) &&
      contains(
        output.ingestion_effective_access_evidence.identities.worker.expected_role_assignments,
        {
          role_name = "Azure Event Hubs Data Sender"
          scope     = module.event_bus.topic_ids["fdai.pantheon.objects"]
        },
      )
    )
    error_message = "the worker role ceiling must be exact and retain account-scoped ADLS plus pantheon-topic receive and send"
  }

  assert {
    condition = (
      length(output.ingestion_effective_access_evidence.identities.migration.expected_role_assignments) == 2 &&
      toset([
        for assignment in output.ingestion_effective_access_evidence.identities.migration.expected_role_assignments :
        assignment.role_name
      ]) == toset(["AcrPull", "Key Vault Secrets User"])
    )
    error_message = "migration authority must remain capped at image pull and administrator-DSN read"
  }
}

run "hub_managed_prerequisites_omit_ingestion_workloads" {
  command = plan

  variables {
    enable_document_ingestion_workloads = false
  }

  assert {
    condition = (
      length(module.ingestion_gateway) == 0 &&
      length(module.ingestion_identity) == 1 &&
      length(module.ingestion_worker_identity) == 1 &&
      length(module.ingestion_migration_identity) == 1 &&
      length(module.document_storage) == 1
    )
    error_message = "Hub-managed ingestion prerequisites must retain identities and storage without Container Apps workloads."
  }

  assert {
    condition = (
      length(azurerm_role_assignment.ingestion_document_data) == 1 &&
      length(azurerm_role_assignment.ingestion_worker_document_data) == 1 &&
      length(azurerm_role_assignment.ingestion_migration_kv_secrets_user) == 1
    )
    error_message = "Hub-managed ingestion prerequisites must retain the reviewed storage and migration role bindings."
  }
}

run "partner_models_use_separate_foundry_account" {
  command = plan

  variables {
    resolved_capabilities = [
      {
        name         = "t1.embedding"
        publisher    = "OpenAI"
        family       = "text-embedding-3-small"
        version      = "1"
        sku          = "Standard"
        capacity_tpm = 10000
      },
      {
        name         = "t2.reasoner.secondary"
        publisher    = "Cohere"
        family       = "cohere-command-a"
        version      = "1"
        sku          = "GlobalStandard"
        capacity_tpm = 10000
      }
    ]
  }

  assert {
    condition     = length(module.llm_foundry_partner) == 1
    error_message = "Partner capabilities must create the dedicated Foundry module."
  }

  assert {
    condition     = keys(module.llm_azure_openai[0].deployments) == ["t1.embedding"]
    error_message = "Partner capabilities must not enter the OpenAI account."
  }

  assert {
    condition     = keys(module.llm_foundry_partner[0].deployments) == ["t2.reasoner.secondary"]
    error_message = "Partner capabilities must remain in the Foundry account."
  }

  assert {
    condition = (
      length(output.llm_model_endpoints) == 2 &&
      output.llm_model_endpoints["azure-openai:oai-fdai"] ==
      "https://oai-fdai.openai.azure.com/" &&
      output.llm_model_endpoints["azure-foundry:aif-fdai-models"] ==
      "https://aif-fdai-models.services.ai.azure.com/"
    )
    error_message = "Partner deployments must publish exact OpenAI and Foundry account endpoints."
  }
}

run "partner_only_models_do_not_create_openai_account" {
  command = plan

  variables {
    enable_document_ingestion = false
    resolved_capabilities = [{
      name         = "t2.reasoner.secondary"
      publisher    = "Cohere"
      family       = "cohere-command-a"
      version      = "1"
      sku          = "GlobalStandard"
      capacity_tpm = 10000
    }]
  }

  assert {
    condition     = length(module.llm_azure_openai) == 0
    error_message = "Partner-only capabilities must not create an Azure OpenAI account."
  }

  assert {
    condition = (
      length(output.llm_model_endpoints) == 1 &&
      output.llm_model_endpoints["azure-foundry:aif-fdai-models"] ==
      "https://aif-fdai-models.services.ai.azure.com/"
    )
    error_message = "Partner-only capabilities must publish only the Foundry endpoint."
  }
}

run "terraform_owned_document_intelligence_binds_effective_worker_access" {
  command = plan

  variables {
    enable_document_intelligence = true
    enable_private_networking    = true
  }

  assert {
    condition = (
      output.document_intelligence_name == "di-fdai" &&
      output.document_intelligence_endpoint == "https://di-fdai.cognitiveservices.azure.com/" &&
      output.document_intelligence_resource_id == "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/di-fdai" &&
      output.document_intelligence_private_endpoint_id == "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.Network/privateEndpoints/pep-di-fdai"
    )
    error_message = "Terraform-owned Document Intelligence must publish deterministic account and private-endpoint outputs."
  }

  assert {
    condition = (
      output.document_ocr_effective_binding_mode == "terraform-owned" &&
      output.document_ocr_effective_endpoint == "https://di-fdai.cognitiveservices.azure.com/" &&
      output.document_ocr_effective_resource_id == "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/di-fdai"
    )
    error_message = "Terraform-owned Document Intelligence must override the effective OCR binding."
  }

  assert {
    condition = (
      length(azurerm_role_assignment.ingestion_ocr_user) == 1 &&
      azurerm_role_assignment.ingestion_ocr_user[0].role_definition_name == "Cognitive Services User" &&
      azurerm_role_assignment.ingestion_ocr_user[0].scope == "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/di-fdai" &&
      azurerm_role_assignment.ingestion_ocr_user[0].principal_id == module.ingestion_worker_identity[0].principal_id
    )
    error_message = "Terraform-owned Document Intelligence must grant the worker Cognitive Services User on the effective resource."
  }

  assert {
    condition = (
      length(output.ingestion_effective_access_evidence.identities.worker.expected_role_assignments) == 7 &&
      contains(
        output.ingestion_effective_access_evidence.identities.worker.expected_role_assignments,
        {
          role_name = "Cognitive Services User"
          scope     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/di-fdai"
        },
      )
    )
    error_message = "The worker role ceiling must include the effective Document Intelligence role assignment."
  }
}

run "channel_edge_identity_gets_platform_dsn_without_external_secrets" {
  command = plan

  variables {
    enable_operator_channel_edge     = true
    operator_channel_edge_secret_ids = []
  }

  assert {
    condition     = length(azurerm_role_assignment.operator_channel_edge_kv_secrets_user) == 1
    error_message = "The platform must grant the channel-edge identity access to its Operator DSN."
  }

  assert {
    condition = keys(azurerm_role_assignment.operator_channel_edge_kv_secrets_user) == [
      local.operator_channel_edge_state_store_secret_id
    ]
    error_message = "Absent provider configuration must add only the platform-owned DSN scope."
  }
}

run "channel_edge_dsn_scope_is_deduplicated_for_existing_inputs" {
  command = plan

  variables {
    enable_operator_channel_edge = true
    operator_channel_edge_secret_ids = [
      "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.KeyVault/vaults/kv-fdai/secrets/fdai-state-store-dsn"
    ]
  }

  assert {
    condition     = length(azurerm_role_assignment.operator_channel_edge_kv_secrets_user) == 1
    error_message = "An existing DSN input must retain one role-assignment state key without duplication."
  }
}

run "cohost_flag_is_rejected" {
  command = plan

  variables {
    ingestion_cohost_worker = true
  }

  expect_failures = [var.ingestion_cohost_worker]
}

run "terraform_owned_document_intelligence_rejects_external_binding" {
  command = plan

  variables {
    enable_document_intelligence = true
    document_ocr_endpoint        = "https://external-ocr.cognitiveservices.azure.com/"
    document_ocr_resource_id     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/external-ocr"
  }

  expect_failures = [check.document_ocr_binding_modes_are_mutually_exclusive]
}

run "worker_scale_to_zero_is_rejected_without_kafka_scaler" {
  command = plan

  variables {
    ingestion_worker_min_replicas = 0
  }

  expect_failures = [var.ingestion_worker_min_replicas]
}

run "disabled_ingestion_emits_inert_evidence" {
  command = plan

  variables {
    enable_document_ingestion = false
    enable_llm                = false
  }

  assert {
    condition     = length(output.llm_model_endpoints) == 0
    error_message = "A disabled LLM deployment must not publish model endpoints."
  }

  assert {
    condition = (
      !output.ingestion_effective_access_evidence.enabled &&
      !output.ingestion_effective_access_evidence.identities.api.present &&
      !output.ingestion_effective_access_evidence.identities.worker.present &&
      !output.ingestion_effective_access_evidence.identities.migration.present &&
      output.ingestion_effective_access_evidence.identities.api.principal_id == "" &&
      output.ingestion_effective_access_evidence.identities.worker.principal_id == "" &&
      output.ingestion_effective_access_evidence.identities.migration.principal_id == "" &&
      length(output.ingestion_effective_access_evidence.identities.api.expected_role_assignments) == 0 &&
      length(output.ingestion_effective_access_evidence.identities.worker.expected_role_assignments) == 0 &&
      length(output.ingestion_effective_access_evidence.identities.migration.expected_role_assignments) == 0
    )
    error_message = "disabled ingestion must emit inert evidence without indexing optional identities"
  }
}
