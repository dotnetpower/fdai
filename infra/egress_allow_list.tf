# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Addresses this installation calls itself, so the outbound traffic control (ex-04) does not report them.
#
# Only full host names belong here. A shared suffix such as windows.net or azurecr.io would also allow
# the storage account or registry of a stranger. The engine and the Azure alert query add the Microsoft
# platform hosts on their own (MICROSOFT_PLATFORM_HOSTS).
locals {
  installation_storage_accounts = concat(
    module.document_storage[*].name,
    module.case_history_storage[*].name,
    module.operational_history_storage[*].name,
    module.decision_evidence_storage[*].name,
    module.rule_catalog_snapshot_storage[*].name,
    azurerm_storage_account.dev_gateway[*].name,
  )

  installation_model_accounts = concat(
    local.openai_enabled ? [local.openai_model_account_name] : [],
    length(module.llm_foundry_partner) > 0 ? [local.partner_model_account_name] : [],
    local.foundry_web_search_enabled ? ["aif-${var.workload}-search${local.full_suffix}${local.global_name_suffix}"] : [],
    var.enable_document_intelligence ? [local.document_intelligence_account_name] : [],
  )

  installation_egress_hosts = distinct([for host in compact(concat(
    [
      "${local.key_vault_name}.vault.azure.net",
      "${local.resolved_acr_name}.azurecr.io",
      "${local.resolved_acr_name}.${var.region}.data.azurecr.io",
      "${local.resolved_postgres_name}.postgres.database.azure.com",
      "${module.event_bus.namespace_name}.servicebus.windows.net",
      "${module.event_bus_auxiliary.namespace_name}.servicebus.windows.net",
      # The regional address that this installation's Application Insights writes to.
      try(nonsensitive(regex("IngestionEndpoint=https://([^/;:]+)", azurerm_application_insights.core.connection_string)[0]), ""),
    ],
    flatten([for name in local.installation_storage_accounts : [
      "${name}.blob.core.windows.net",
      "${name}.dfs.core.windows.net",
    ]]),
    flatten([for name in local.installation_model_accounts : [
      "${name}.openai.azure.com",
      "${name}.cognitiveservices.azure.com",
      "${name}.services.ai.azure.com",
    ]]),
    flatten([for id in local.mandatory_workspace_customer_ids : [
      "${id}.ods.opinsights.azure.com",
      "${id}.oms.opinsights.azure.com",
    ]]),
    azurerm_communication_service.notifications[*].hostname,
    var.model_apim_gateway == null ? [] : [try(regex("^https://([^/:]+)", var.model_apim_gateway.gateway_url)[0], "")],
  )) : lower(host)])

  mandatory_allowed_egress_hosts = distinct(concat(
    [for domain in var.mandatory_allowed_egress_domains : lower(domain)],
    local.installation_egress_hosts,
  ))
}
