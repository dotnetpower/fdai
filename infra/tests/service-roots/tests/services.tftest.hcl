mock_provider "azurerm" {}

run "core_control_plane_plan" {
  command = plan
  module { source = "../../services/core-control-plane" }
  variables {
    name            = "ca-fdai-core"
    source_revision = "0123456789abcdef0123456789abcdef01234567"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    bootstrap = {
      azure_tenant_id       = "tenant-example"
      azure_subscription_id = "subscription-example"
      azure_region          = "example-region"
      postgres_host         = "postgres.example.com"
      postgres_database     = "fdai"
    }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core", client_id = "core-client" }
    event_topics = { events = "object.event", executor_command = "object.executor-command", executor_receipt = "object.executor-receipt" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/core-dsn", host = "postgres.example.com", role = "fdai_core" }
    llm = {
      endpoint = "https://oai-fdai.openai.azure.com"
      model_endpoints = {
        "azure-openai:oai-fdai"         = "https://oai-fdai.openai.azure.com"
        "azure-foundry:aif-fdai-models" = "https://aif-fdai-models.services.ai.azure.com"
      }
    }
    observation_context = {
      enabled                              = true
      signing_seed_secret_id               = "https://example.vault.azure.net/secrets/ohl-signing-seed"
      executor_credential_lineage          = "azure-managed-identity:executor"
      vm_start_executor_credential_lineage = "azure-managed-identity:vm-start-executor"
      source_credential_lineage            = "azure-managed-identity:inventory"
      source_identity_client_id            = "00000000-0000-0000-0000-000000000003"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/fdai@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
  }
  assert {
    condition     = output.service.name == "ca-fdai-core"
    error_message = "Core root must preserve its service name."
  }
  assert {
    condition     = output.rollback_contract.strategy == "previous-revision"
    error_message = "Core root must expose its rollback contract."
  }
}

run "core_mandatory_alert_intake_plan" {
  command = plan
  module { source = "../../services/core-control-plane" }
  variables {
    mandatory_monitoring = {
      enabled                  = true
      alert_eventhub_bootstrap = "evhns-example-ops.servicebus.windows.net:9093"
    }
    installation_role_proofs = ["e3bcf3178de4838ae31c4813fcffafed"]
    name                     = "ca-fdai-core"
    source_revision          = "0123456789abcdef0123456789abcdef01234567"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    bootstrap = {
      azure_tenant_id       = "tenant-example"
      azure_subscription_id = "subscription-example"
      azure_region          = "example-region"
      postgres_host         = "postgres.example.com"
      postgres_database     = "fdai"
    }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core", client_id = "core-client" }
    event_topics = { events = "object.event", executor_command = "object.executor-command", executor_receipt = "object.executor-receipt" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/core-dsn", host = "postgres.example.com", role = "fdai_core" }
    llm = {
      endpoint = "https://oai-fdai.openai.azure.com"
      model_endpoints = {
        "azure-openai:oai-fdai"         = "https://oai-fdai.openai.azure.com"
        "azure-foundry:aif-fdai-models" = "https://aif-fdai-models.services.ai.azure.com"
      }
    }
    observation_context = {
      enabled                              = true
      signing_seed_secret_id               = "https://example.vault.azure.net/secrets/ohl-signing-seed"
      executor_credential_lineage          = "azure-managed-identity:executor"
      vm_start_executor_credential_lineage = "azure-managed-identity:vm-start-executor"
      source_credential_lineage            = "azure-managed-identity:inventory"
      source_identity_client_id            = "00000000-0000-0000-0000-000000000003"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/fdai@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
  }
  assert {
    condition     = output.service.name == "ca-fdai-core"
    error_message = "Core root must preserve its service name."
  }
  assert {
    condition     = output.rollback_contract.strategy == "previous-revision"
    error_message = "Core root must expose its rollback contract."
  }
}

run "core_mandatory_alert_intake_rejects_a_non_kafka_bootstrap" {
  command = plan
  module { source = "../../services/core-control-plane" }
  variables {
    mandatory_monitoring = {
      enabled                  = true
      alert_eventhub_bootstrap = "https://evhns-example-ops.servicebus.windows.net"
    }
    name            = "ca-fdai-core"
    source_revision = "0123456789abcdef0123456789abcdef01234567"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    bootstrap = {
      azure_tenant_id       = "tenant-example"
      azure_subscription_id = "subscription-example"
      azure_region          = "example-region"
      postgres_host         = "postgres.example.com"
      postgres_database     = "fdai"
    }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core", client_id = "core-client" }
    event_topics = { events = "object.event", executor_command = "object.executor-command", executor_receipt = "object.executor-receipt" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/core-dsn", host = "postgres.example.com", role = "fdai_core" }
    llm = {
      endpoint = "https://oai-fdai.openai.azure.com"
      model_endpoints = {
        "azure-openai:oai-fdai"         = "https://oai-fdai.openai.azure.com"
        "azure-foundry:aif-fdai-models" = "https://aif-fdai-models.services.ai.azure.com"
      }
    }
    observation_context = {
      enabled                              = true
      signing_seed_secret_id               = "https://example.vault.azure.net/secrets/ohl-signing-seed"
      executor_credential_lineage          = "azure-managed-identity:executor"
      vm_start_executor_credential_lineage = "azure-managed-identity:vm-start-executor"
      source_credential_lineage            = "azure-managed-identity:inventory"
      source_identity_client_id            = "00000000-0000-0000-0000-000000000003"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/fdai@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
  }
  expect_failures = [var.mandatory_monitoring]
}

run "core_catalog_freshness_selected" {
  command = plan
  module { source = "../../services/core-control-plane" }
  variables {
    name            = "ca-fdai-core"
    source_revision = "0123456789abcdef0123456789abcdef01234567"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    bootstrap = {
      azure_tenant_id       = "tenant-example"
      azure_subscription_id = "subscription-example"
      azure_region          = "example-region"
      postgres_host         = "postgres.example.com"
      postgres_database     = "fdai"
    }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core", client_id = "core-client" }
    event_topics = { events = "object.event", executor_command = "object.executor-command", executor_receipt = "object.executor-receipt" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/core-dsn", host = "postgres.example.com", role = "fdai_core" }
    llm = {
      endpoint = "https://oai-fdai.openai.azure.com"
      model_endpoints = {
        "azure-openai:oai-fdai"         = "https://oai-fdai.openai.azure.com"
        "azure-foundry:aif-fdai-models" = "https://aif-fdai-models.services.ai.azure.com"
      }
    }
    observation_context = {
      enabled                              = true
      signing_seed_secret_id               = "https://example.vault.azure.net/secrets/ohl-signing-seed"
      executor_credential_lineage          = "azure-managed-identity:executor"
      vm_start_executor_credential_lineage = "azure-managed-identity:vm-start-executor"
      source_credential_lineage            = "azure-managed-identity:inventory"
      source_identity_client_id            = "00000000-0000-0000-0000-000000000003"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/fdai@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
    catalog_freshness = {
      metadata_url   = "https://releases.example.invalid/v1/catalog/metadata"
      root_key_ids   = ["ed25519-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "ed25519-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"]
      root_threshold = 2
    }
  }
  assert {
    condition     = output.service.name == "ca-fdai-core"
    error_message = "A valid catalog freshness selection must keep the Core root plannable."
  }
}

run "core_catalog_freshness_requires_https" {
  command = plan
  module { source = "../../services/core-control-plane" }
  expect_failures = [var.catalog_freshness]
  variables {
    name            = "ca-fdai-core"
    source_revision = "0123456789abcdef0123456789abcdef01234567"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    bootstrap = {
      azure_tenant_id       = "tenant-example"
      azure_subscription_id = "subscription-example"
      azure_region          = "example-region"
      postgres_host         = "postgres.example.com"
      postgres_database     = "fdai"
    }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core", client_id = "core-client" }
    event_topics = { events = "object.event", executor_command = "object.executor-command", executor_receipt = "object.executor-receipt" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/core-dsn", host = "postgres.example.com", role = "fdai_core" }
    llm = {
      endpoint = "https://oai-fdai.openai.azure.com"
      model_endpoints = {
        "azure-openai:oai-fdai"         = "https://oai-fdai.openai.azure.com"
        "azure-foundry:aif-fdai-models" = "https://aif-fdai-models.services.ai.azure.com"
      }
    }
    observation_context = {
      enabled                              = true
      signing_seed_secret_id               = "https://example.vault.azure.net/secrets/ohl-signing-seed"
      executor_credential_lineage          = "azure-managed-identity:executor"
      vm_start_executor_credential_lineage = "azure-managed-identity:vm-start-executor"
      source_credential_lineage            = "azure-managed-identity:inventory"
      source_identity_client_id            = "00000000-0000-0000-0000-000000000003"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/fdai@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
    catalog_freshness = {
      metadata_url = "http://releases.example.invalid/v1/catalog/metadata"
      root_key_ids = ["ed25519-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]
    }
  }
}

run "core_catalog_freshness_requires_a_pin" {
  command = plan
  module { source = "../../services/core-control-plane" }
  expect_failures = [var.catalog_freshness]
  variables {
    name            = "ca-fdai-core"
    source_revision = "0123456789abcdef0123456789abcdef01234567"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    bootstrap = {
      azure_tenant_id       = "tenant-example"
      azure_subscription_id = "subscription-example"
      azure_region          = "example-region"
      postgres_host         = "postgres.example.com"
      postgres_database     = "fdai"
    }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core", client_id = "core-client" }
    event_topics = { events = "object.event", executor_command = "object.executor-command", executor_receipt = "object.executor-receipt" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/core-dsn", host = "postgres.example.com", role = "fdai_core" }
    llm = {
      endpoint = "https://oai-fdai.openai.azure.com"
      model_endpoints = {
        "azure-openai:oai-fdai"         = "https://oai-fdai.openai.azure.com"
        "azure-foundry:aif-fdai-models" = "https://aif-fdai-models.services.ai.azure.com"
      }
    }
    observation_context = {
      enabled                              = true
      signing_seed_secret_id               = "https://example.vault.azure.net/secrets/ohl-signing-seed"
      executor_credential_lineage          = "azure-managed-identity:executor"
      vm_start_executor_credential_lineage = "azure-managed-identity:vm-start-executor"
      source_credential_lineage            = "azure-managed-identity:inventory"
      source_identity_client_id            = "00000000-0000-0000-0000-000000000003"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/fdai@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
    catalog_freshness = {
      metadata_url = "https://releases.example.invalid/v1/catalog/metadata"
    }
  }
}

run "core_catalog_freshness_rejects_a_pin_without_a_url" {
  command = plan
  module { source = "../../services/core-control-plane" }
  expect_failures = [var.catalog_freshness]
  variables {
    name            = "ca-fdai-core"
    source_revision = "0123456789abcdef0123456789abcdef01234567"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    bootstrap = {
      azure_tenant_id       = "tenant-example"
      azure_subscription_id = "subscription-example"
      azure_region          = "example-region"
      postgres_host         = "postgres.example.com"
      postgres_database     = "fdai"
    }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core", client_id = "core-client" }
    event_topics = { events = "object.event", executor_command = "object.executor-command", executor_receipt = "object.executor-receipt" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/core-dsn", host = "postgres.example.com", role = "fdai_core" }
    llm = {
      endpoint = "https://oai-fdai.openai.azure.com"
      model_endpoints = {
        "azure-openai:oai-fdai"         = "https://oai-fdai.openai.azure.com"
        "azure-foundry:aif-fdai-models" = "https://aif-fdai-models.services.ai.azure.com"
      }
    }
    observation_context = {
      enabled                              = true
      signing_seed_secret_id               = "https://example.vault.azure.net/secrets/ohl-signing-seed"
      executor_credential_lineage          = "azure-managed-identity:executor"
      vm_start_executor_credential_lineage = "azure-managed-identity:vm-start-executor"
      source_credential_lineage            = "azure-managed-identity:inventory"
      source_identity_client_id            = "00000000-0000-0000-0000-000000000003"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/fdai@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
    catalog_freshness = {
      root_key_ids = ["ed25519-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]
    }
  }
}

run "core_catalog_freshness_rejects_a_fast_refresh" {
  command = plan
  module { source = "../../services/core-control-plane" }
  expect_failures = [var.catalog_freshness]
  variables {
    name            = "ca-fdai-core"
    source_revision = "0123456789abcdef0123456789abcdef01234567"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/fdai@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    bootstrap = {
      azure_tenant_id       = "tenant-example"
      azure_subscription_id = "subscription-example"
      azure_region          = "example-region"
      postgres_host         = "postgres.example.com"
      postgres_database     = "fdai"
    }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core", client_id = "core-client" }
    event_topics = { events = "object.event", executor_command = "object.executor-command", executor_receipt = "object.executor-receipt" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/core-dsn", host = "postgres.example.com", role = "fdai_core" }
    llm = {
      endpoint = "https://oai-fdai.openai.azure.com"
      model_endpoints = {
        "azure-openai:oai-fdai"         = "https://oai-fdai.openai.azure.com"
        "azure-foundry:aif-fdai-models" = "https://aif-fdai-models.services.ai.azure.com"
      }
    }
    observation_context = {
      enabled                              = true
      signing_seed_secret_id               = "https://example.vault.azure.net/secrets/ohl-signing-seed"
      executor_credential_lineage          = "azure-managed-identity:executor"
      vm_start_executor_credential_lineage = "azure-managed-identity:vm-start-executor"
      source_credential_lineage            = "azure-managed-identity:inventory"
      source_identity_client_id            = "00000000-0000-0000-0000-000000000003"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/fdai@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
    catalog_freshness = {
      metadata_url    = "https://releases.example.invalid/v1/catalog/metadata"
      root_key_ids    = ["ed25519-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]
      refresh_seconds = 5
    }
  }
}

run "operator_service_plan" {
  command = plan
  module { source = "../../services/operator-service" }
  variables {
    cost_pseudonym_key_secret_id = "https://example.vault.azure.net/secrets/cost-pseudonym-key"
    name                         = "ca-fdai-operator-api"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/operator@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    identity = {
      runtime_resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-operator"
      runtime_client_id   = "operator-client"
      command_resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-command"
      command_client_id   = "command-client"
    }
    event_topics = { events = "object.event" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/operator-dsn", host = "postgres.example.com", role = "fdai_operator" }
    rollback     = { strategy = "previous-revision", previous_image = "registry.example.com/operator@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env  = "dev"
    auth         = { tenant_id = "example-tenant", api_audience = "00000000-0000-0000-0000-000000000000" }
    rbac = {
      readers_group_id      = "readers-group"
      contributors_group_id = "contributors-group"
      approvers_group_id    = "approvers-group"
      owners_group_id       = "owners-group"
      break_glass_group_id  = "break-glass-group"
    }
    cors_allow_origins = "https://console.example.com"
  }
  assert {
    condition     = output.service.name == "ca-fdai-operator-api"
    error_message = "Operator root must preserve its service name."
  }
}

run "document_ingestion_api_plan" {
  command = plan
  module { source = "../../services/document-ingestion-api" }
  variables {
    name = "ca-fdai-ingestion"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image          = "registry.example.com/ingestion@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    identity       = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-ingestion", client_id = "ingestion-client" }
    event_topics   = { pipeline_stages = "fdai.pipeline.stages" }
    database       = { dsn_secret_id = "https://example.vault.azure.net/secrets/ingestion-dsn", host = "postgres.example.com", role = "fdai_ingestion_api" }
    document_store = { account_name = "storageexample", account_url = "https://storage.example.com", source_file_system = "documents" }
    rollback       = { strategy = "previous-revision", previous_image = "registry.example.com/ingestion@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env    = "dev"
    auth           = { tenant_id = "example-tenant", api_audience = "00000000-0000-0000-0000-000000000000" }
    rbac = {
      readers_group_id      = "readers-group"
      contributors_group_id = "contributors-group"
      approvers_group_id    = "approvers-group"
      owners_group_id       = "owners-group"
      break_glass_group_id  = "break-glass-group"
    }
    embedding          = { endpoint = "https://embedding.example.com", deployment = "embedding-example" }
    cors_allow_origins = "https://console.example.com"
  }
  assert {
    condition     = output.service.name == "ca-fdai-ingestion"
    error_message = "Ingestion API root must preserve its service name."
  }
}

run "document_processing_worker_plan" {
  command = plan
  module { source = "../../services/document-processing-worker" }
  variables {
    name = "ca-fdai-document-worker"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image        = "registry.example.com/document-worker@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    clamav       = { image = "registry.example.com/clamav@sha256:2222222222222222222222222222222222222222222222222222222222222222", host = "127.0.0.1", port = 3310 }
    identity     = { resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-document-worker", client_id = "document-worker-client" }
    event_topics = { pipeline_stages = "fdai.pipeline.stages", pantheon_objects = "fdai.pantheon.objects" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/document-worker-dsn", host = "postgres.example.com", role = "fdai_ingestion_worker" }
    document_store = {
      account_name        = "storageexample"
      account_url         = "https://storage.example.com"
      source_file_system  = "documents"
      derived_file_system = "derived"
    }
    rollback    = { strategy = "previous-revision", previous_image = "registry.example.com/document-worker@sha256:1111111111111111111111111111111111111111111111111111111111111111" }
    runtime_env = "dev"
    embedding   = { endpoint = "https://embedding.example.com", deployment = "embedding-example" }
  }
  assert {
    condition     = output.service.name == "ca-fdai-document-worker"
    error_message = "Document worker root must preserve its service name."
  }
}

run "isolated_executor_plan" {
  command = plan
  module { source = "../../services/isolated-executor" }
  variables {
    name = "ca-fdai-executor"
    platform = {
      resource_group_name          = "rg-example"
      container_app_environment_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.App/managedEnvironments/cae-example"
      acr_login_server             = "registry.example.com"
      kafka_bootstrap_servers      = "kafka.example.com:9093"
    }
    image = "registry.example.com/executor@sha256:0000000000000000000000000000000000000000000000000000000000000000"
    identity = {
      transport_resource_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-executor-transport"
      transport_client_id    = "executor-transport-client"
      change_resource_id     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-executor-change"
      change_client_id       = "executor-change-client"
      resilience_resource_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-executor-resilience"
      resilience_client_id   = "executor-resilience-client"
      finops_resource_id     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-example/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-executor-finops"
      finops_client_id       = "executor-finops-client"
    }
    event_topics = { command = "object.executor-command", receipt = "object.executor-receipt", dlq_suffix = ".dlq" }
    database     = { dsn_secret_id = "https://example.vault.azure.net/secrets/executor-dsn", host = "postgres.example.com", role = "fdai_executor" }
    rollback     = { strategy = "previous-revision", previous_image = "registry.example.com/executor@sha256:1111111111111111111111111111111111111111111111111111111111111111", authority_fallback = "core-in-process" }
    runtime_env  = "dev"
    authority    = { cutover = false, dev_operations_gateway_url = "", dev_operations_gateway_audience = "" }
  }
  assert {
    condition     = output.service.name == "ca-fdai-executor"
    error_message = "Executor root must preserve its service name."
  }
  assert {
    condition     = output.rollback_contract.authority_fallback == "core-in-process"
    error_message = "Executor root must expose its authority fallback."
  }
}
