# Offline mock plans for multi-workspace coverage (one rule set per existing Log Analytics workspace).
# Run: terraform -chdir=infra/modules/observability/mandatory-scheduled-queries test

mock_provider "azurerm" {}

variables {
  resource_group_name        = "rg-fdai-test"
  location                   = "koreacentral"
  name_prefix                = "sq-fdai-test"
  log_analytics_workspace_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.OperationalInsights/workspaces/law-primary"
  critical_action_group_id   = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-critical"
  medium_action_group_id     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-medium"
}

run "primary_only_keeps_addresses_and_names" {
  command = plan

  assert {
    condition     = length(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory) == 22
    error_message = "Primary-only deployments must keep exactly the 22 mandatory scheduled query rules."
  }

  # Addresses stay keyed by the bare rule key and names stay <name_prefix>-<rule>, so an existing
  # single-workspace state plans in-place (no destroy/recreate).
  assert {
    condition = alltrue([
      for k, r in azurerm_monitor_scheduled_query_rules_alert_v2.mandatory :
      !strcontains(k, "/") && r.name == "${var.name_prefix}-${k}" && r.scopes == tolist([var.log_analytics_workspace_id])
    ])
    error_message = "Primary rules must keep the original for_each keys, names, and single primary scope."
  }

  assert {
    condition = (
      azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["pq-02-config-network-slot-drift"].name == "sq-fdai-test-pq-02-config-network-slot-drift" &&
      azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-11-defender-high-medium-alerts"].name == "sq-fdai-test-ex-11-defender-high-medium-alerts"
    )
    error_message = "Primary rule names must be byte-identical to the single-workspace layout."
  }

  assert {
    condition = alltrue([
      for r in azurerm_monitor_scheduled_query_rules_alert_v2.mandatory : !contains(keys(r.tags), "fdai_workspace_key")
    ])
    error_message = "Primary rule tags must not change (no fdai_workspace_key tag)."
  }

  assert {
    condition     = output.scheduled_query_workspace_count == 1 && output.scheduled_query_rule_count_per_workspace == 22
    error_message = "Primary-only deployments report one workspace and 22 rules per workspace."
  }
}

run "three_workspaces_create_one_rule_set_each" {
  command = plan

  variables {
    log_analytics_workspaces = {
      central-a = "/subscriptions/11111111-1111-1111-1111-111111111111/resourceGroups/rg-central/providers/Microsoft.OperationalInsights/workspaces/law-central-a"
      central-b = "/subscriptions/22222222-2222-2222-2222-222222222222/resourceGroups/rg-central/providers/Microsoft.OperationalInsights/workspaces/law-central-b"
    }
  }

  assert {
    condition     = length(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory) == 22 * 3
    error_message = "Three workspaces must produce 22 x 3 scheduled query rules."
  }

  assert {
    condition     = length(distinct([for r in azurerm_monitor_scheduled_query_rules_alert_v2.mandatory : r.name])) == 22 * 3
    error_message = "Every per-workspace rule name must be unique."
  }

  assert {
    condition = (
      azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["pq-02-config-network-slot-drift"].name == "sq-fdai-test-pq-02-config-network-slot-drift" &&
      azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["central-a/pq-02-config-network-slot-drift"].name == "sq-fdai-test-central-a-pq-02-config-network-slot-drift" &&
      azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["central-b/pq-02-config-network-slot-drift"].scopes == tolist([var.log_analytics_workspaces["central-b"]])
    )
    error_message = "Primary keeps its address/name; additional workspaces use <ws>/<rule> keys, <prefix>-<ws>-<rule> names, and their own scope."
  }

  assert {
    condition = alltrue([
      for k, r in azurerm_monitor_scheduled_query_rules_alert_v2.mandatory :
      !strcontains(k, "/") || (
        r.tags["fdai_workspace_key"] == split("/", k)[0] &&
        r.tags["fdai_control_key"] == split("/", k)[1] &&
        one(r.criteria[*].query) == one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory[split("/", k)[1]].criteria[*].query) &&
        one(r.action[*].action_groups) == one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory[split("/", k)[1]].action[*].action_groups)
      )
    ])
    error_message = "Additional-workspace rules must reuse the primary query and routing unchanged and carry workspace/control tags."
  }

  assert {
    condition     = output.scheduled_query_workspace_count == 3
    error_message = "Three workspaces must be reported."
  }
}

run "reserved_primary_key_is_rejected" {
  command = plan

  variables {
    log_analytics_workspaces = {
      primary = "/subscriptions/11111111-1111-1111-1111-111111111111/resourceGroups/rg-central/providers/Microsoft.OperationalInsights/workspaces/law-central-a"
    }
  }

  expect_failures = [var.log_analytics_workspaces]
}
