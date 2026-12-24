# Offline mock plans for the 21-control mandatory Activity Log Alert set and its priority routing.
# Run: terraform -chdir=infra/modules/security/mandatory-activity-log-alerts test

mock_provider "azurerm" {}

variables {
  subscription_id              = "/subscriptions/00000000-0000-0000-0000-000000000000"
  resource_group_name          = "rg-fdai-test"
  critical_action_group_id     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-critical"
  medium_action_group_id       = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-medium"
  fdai_webhook_action_group_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-webhook"
}

run "all_21_controls_and_default_routing" {
  command = plan

  assert {
    condition = alltrue([
      for n in range(1, 22) : anytrue([
        for k in keys(azurerm_monitor_activity_log_alert.mandatory) : startswith(k, format("al-%02d-", n)) || startswith(k, format("al-%02d", n))
      ])
    ])
    error_message = "Every mandatory control al-01..al-21 must have at least one Activity Log Alert."
  }

  assert {
    condition = alltrue([
      for k in [
        "al-07-vm-runcommand-action",
        "al-12-elevate-access",
        "al-14-diagnostic-settings-delete",
        "al-15-policy-assignments-delete",
        "al-17-defender-pricings-write",
        "al-18-basic-publishing-creds-write",
      ] : one([for a in azurerm_monitor_activity_log_alert.mandatory[k].action : a.action_group_id]) == var.critical_action_group_id
    ])
    error_message = "Unconditional High controls #7/#12/#14/#15/#17/#18 must page the critical Action Group."
  }

  assert {
    condition = alltrue([
      for k in [
        "al-01-publishxml",
        "al-02-listpublishingcredentials",
        "al-04-func-host-listkeys",
        "al-06-role-assignments-write",
        "al-08-aoai-account-write",
        "al-10a-nsg-rule-write",
        "al-19a-aoai-listkeys",
        "al-20-aoai-deployments-write",
      ] : one([for a in azurerm_monitor_activity_log_alert.mandatory[k].action : a.action_group_id]) == var.fdai_webhook_action_group_id
    ])
    error_message = "Contextual High controls #1/#2/#4/#6/#8/#10/#19/#20 must route to the FDAI webhook filter by default."
  }

  assert {
    condition = alltrue([
      for k in [
        "al-03-config-list",
        "al-05-sites-start",
        "al-09a-sites-write",
        "al-11-vm-runcommands-write",
        "al-13-role-definitions-write",
        "al-16-locks-delete",
        "al-21-storage-listkeys",
      ] : one([for a in azurerm_monitor_activity_log_alert.mandatory[k].action : a.action_group_id]) == var.medium_action_group_id
    ])
    error_message = "Medium controls #3/#5/#9/#11/#13/#16/#21 must route to the medium Action Group."
  }

  assert {
    condition     = alltrue([for k, v in output.action_group_routes : contains(["critical", "webhook", "medium"], v)])
    error_message = "Every rule must resolve to a known routing class."
  }

  assert {
    condition     = length(output.dine_baseline.rules) == length(azurerm_monitor_activity_log_alert.mandatory) && length(output.dine_baseline.digest) == 16
    error_message = "dine_baseline must expose every rule and a 16-char digest for the Azure Policy DINE definition."
  }

  assert {
    condition     = alltrue([for a in azurerm_monitor_activity_log_alert.mandatory : a.tags["fdai_rules_digest"] == output.dine_baseline.digest])
    error_message = "Terraform-managed alerts must carry the DINE rules digest tag (prevents duplicate DINE deployment)."
  }
}

run "contextual_high_direct_sms" {
  command = plan

  variables {
    direct_sms_for_contextual_high = true
  }

  assert {
    condition = alltrue([
      for k in [
        "al-01-publishxml",
        "al-02-listpublishingcredentials",
        "al-04-func-host-listkeys",
        "al-06-role-assignments-write",
        "al-08-aoai-account-write",
        "al-10a-nsg-rule-write",
        "al-19a-aoai-listkeys",
        "al-20-aoai-deployments-write",
      ] : one([for a in azurerm_monitor_activity_log_alert.mandatory[k].action : a.action_group_id]) == var.critical_action_group_id
    ])
    error_message = "direct_sms_for_contextual_high = true must route contextual High controls to the critical Action Group."
  }

  assert {
    condition     = one([for a in azurerm_monitor_activity_log_alert.mandatory["al-21-storage-listkeys"].action : a.action_group_id]) == var.medium_action_group_id
    error_message = "Medium controls stay on the medium Action Group when direct SMS is enabled."
  }
}

run "al17_al18_native_demoted_to_medium" {
  command = plan

  variables {
    native_unfiltered_al17_al18_to_critical = false
  }

  assert {
    condition = alltrue([
      for k in [
        "al-17-defender-pricings-write",
        "al-18-basic-publishing-creds-write",
        "al-18b-slots-basic-publishing-creds-write",
      ] : one([for a in azurerm_monitor_activity_log_alert.mandatory[k].action : a.action_group_id]) == var.medium_action_group_id
    ])
    error_message = "native_unfiltered_al17_al18_to_critical = false must route unfiltered native AL-17/AL-18 alerts to the medium Action Group."
  }

  assert {
    condition     = one([for a in azurerm_monitor_activity_log_alert.mandatory["al-12-elevate-access"].action : a.action_group_id]) == var.critical_action_group_id
    error_message = "Other unconditional High controls must still page critical."
  }
}
