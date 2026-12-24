mock_provider "azurerm" {}

run "standard_accepts_ten_entities" {
  command = plan

  variables {
    name                = "evhns-fdai-example"
    location            = "example-region"
    resource_group_name = "rg-example"
    topics = [
      "fdai.change.events",
      "fdai.dr.events",
      "fdai.finops.events",
      "fdai.pantheon.objects",
    ]
    auxiliary_topics = ["fdai.hil.decisions", "fdai.pipeline.stages"]
  }
}

run "standard_rejects_more_than_ten_entities" {
  command = plan

  variables {
    name                = "evhns-fdai-example"
    location            = "example-region"
    resource_group_name = "rg-example"
    topics = [
      "fdai.change.events",
      "fdai.dr.events",
      "fdai.finops.events",
      "fdai.pantheon.objects",
      "operator.semantic-turn.requests",
    ]
    auxiliary_topics = ["fdai.hil.decisions", "fdai.pipeline.stages"]
  }

  expect_failures = [azurerm_eventhub_namespace.primary]
}

run "primary_rejects_legacy_product_prefix" {
  command = plan

  variables {
    name                = "evhns-fdai-example"
    location            = "example-region"
    resource_group_name = "rg-example"
    topics              = ["aw.change.events"]
  }

  expect_failures = [var.topics]
}

run "auxiliary_rejects_legacy_product_prefix" {
  command = plan

  variables {
    name                = "evhns-fdai-example"
    location            = "example-region"
    resource_group_name = "rg-example"
    topics              = ["fdai.change.events"]
    auxiliary_topics    = ["aw.pipeline.stages"]
  }

  expect_failures = [var.auxiliary_topics]
}

run "topic_retention_expires_transport_payloads" {
  command = plan

  variables {
    name                = "evhns-fdai-example"
    location            = "example-region"
    resource_group_name = "rg-example"
    topics              = ["object.context-index"]
  }

  assert {
    condition     = azurerm_eventhub.topic["object.context-index"].message_retention == 1
    error_message = "primary transport payloads must expire after one day"
  }

  assert {
    condition     = azurerm_eventhub.dlq["object.context-index"].message_retention == 7
    error_message = "dead-letter transport payloads must expire after seven days"
  }
}

run "trusted_services_open_only_a_private_namespace" {
  command = plan

  variables {
    name                           = "evhns-fdai-example"
    location                       = "example-region"
    resource_group_name            = "rg-example"
    topics                         = ["fdai.change.events"]
    auxiliary_topics               = ["mandatory-alerts"]
    public_network_access_enabled  = false
    trusted_service_access_enabled = true
  }

  assert {
    condition = (
      one(azurerm_eventhub_namespace.primary.network_rulesets).trusted_service_access_enabled &&
      !one(azurerm_eventhub_namespace.primary.network_rulesets).public_network_access_enabled &&
      one(azurerm_eventhub_namespace.primary.network_rulesets).default_action == "Deny"
    )
    error_message = "A private namespace must admit trusted Microsoft services and nothing else."
  }
}
