# Offline mock plans for the mandatory Activity Log Alert set: grouping, quota, and routing.
# Run: terraform -chdir=infra/modules/security/mandatory-activity-log-alerts test

mock_provider "azapi" {}

variables {
  subscription_id              = "/subscriptions/00000000-0000-0000-0000-000000000000"
  resource_group_name          = "rg-fdai-test"
  critical_action_group_id     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-critical"
  medium_action_group_id       = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-medium"
  fdai_webhook_action_group_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-webhook"
}

run "grouping_stays_far_below_the_quota" {
  command = plan

  assert {
    condition     = output.alert_rule_count == 36 && output.alert_rule_count < 50
    error_message = "The baseline must stay at 36 rules, below 50 of the 100 rules Azure allows per subscription."
  }

  assert {
    condition = toset([for r in values(output.dine_baseline.rules) : r.control_id]) == toset([
      for n in concat([1], range(3, 31), [32]) : format("fdai.mon.al-%02d", n)
    ])
    error_message = "Every control from al-01 to al-32 must have a native rule, except al-02 and al-31."
  }

  assert {
    condition = (
      length(flatten([for r in values(output.dine_baseline.rules) : r.operations])) == 118 &&
      length(distinct([for op in flatten([for r in values(output.dine_baseline.rules) : r.operations]) : lower(op)])) == 118
    )
    error_message = "All 118 operations must be present and no operation may appear in two rules."
  }

  assert {
    condition = alltrue([
      for k, a in azapi_resource.mandatory : (
        a.type == "Microsoft.Insights/activityLogAlerts@2020-10-01" &&
        a.name == "fdai-mon-${k}" &&
        a.parent_id == "${var.subscription_id}/resourceGroups/${var.resource_group_name}" &&
        [for c in a.body.properties.condition.allOf : c.equals if try(c.field, "") == "category"][0] == "Administrative" &&
        [for c in a.body.properties.condition.allOf : c.equals if try(c.field, "") == "status"][0] == "Succeeded" &&
        # The condition of each rule matches exactly the operations of its group.
        tolist(concat(
          [for c in a.body.properties.condition.allOf : c.equals if try(c.field, "") == "operationName"],
          flatten([for c in a.body.properties.condition.allOf : [for o in try(c.anyOf, []) : o.equals if o.field == "operationName"]]),
        )) == tolist(output.dine_baseline.rules[k].operations)
      )
    ])
    error_message = "Every rule must filter Administrative + Succeeded and exactly its own operations."
  }

  assert {
    condition = (
      length(azapi_resource.mandatory["al-06-contextual"].body.properties.condition.allOf) == 3 &&
      alltrue([for c in azapi_resource.mandatory["al-06-contextual"].body.properties.condition.allOf : !can(c.anyOf)]) &&
      length([for c in azapi_resource.mandatory["al-10-contextual"].body.properties.condition.allOf : c.anyOf if can(c.anyOf)][0]) == 15
    )
    error_message = "One operation must render as a leaf condition and several operations as one anyOf."
  }

  assert {
    condition     = length(output.dine_baseline.digest) == 16 && alltrue([for a in azapi_resource.mandatory : a.tags["fdai_rules_digest"] == output.dine_baseline.digest])
    error_message = "Terraform-managed alerts must carry the DINE rules digest tag (prevents duplicate DINE deployment)."
  }
}

# Pins every new or split control operation to its expected rule.
run "extended_operations_land_in_the_expected_rule" {
  command = plan

  assert {
    condition = alltrue([
      for k, ops in {
        # Azure rejects the whole rule when one operation name is unknown to it. These are the accepted names.
        "al-03-standard"   = ["microsoft.web/sites/config/list/action", "microsoft.web/sites/slots/config/list/action"]
        "al-04-contextual" = ["microsoft.web/sites/host/listkeys/action", "microsoft.web/sites/slots/host/listkeys/action"]
        "al-07-immediate" = [
          "microsoft.compute/virtualmachines/runcommand/action", "microsoft.compute/virtualmachines/extensions/write",
          "microsoft.compute/virtualmachinescalesets/virtualmachines/runcommand/action",
          "microsoft.compute/virtualmachinescalesets/extensions/write",
          "microsoft.compute/virtualmachinescalesets/virtualmachines/extensions/write",
          "microsoft.hybridcompute/machines/extensions/write", "microsoft.serialconsole/serialports/connect/action",
        ]
        "al-11-standard" = [
          "microsoft.compute/virtualmachines/runcommands/write",
          "microsoft.compute/virtualmachinescalesets/virtualmachines/runcommands/write",
          "microsoft.hybridcompute/machines/runcommands/write",
        ]
        "al-14-immediate" = [
          "microsoft.insights/diagnosticsettings/delete", "microsoft.insights/activitylogalerts/delete",
          "microsoft.insights/scheduledqueryrules/delete", "microsoft.insights/actiongroups/delete",
          "microsoft.insights/metricalerts/delete", "microsoft.alertsmanagement/actionrules/delete",
        ]
        "al-14-contextual" = [
          "microsoft.insights/diagnosticsettings/write", "microsoft.insights/activitylogalerts/write",
          "microsoft.insights/scheduledqueryrules/write", "microsoft.insights/actiongroups/write",
          "microsoft.insights/metricalerts/write", "microsoft.alertsmanagement/actionrules/write",
        ]
        "al-15-immediate" = [
          "microsoft.authorization/policyassignments/delete", "microsoft.authorization/policyexemptions/write",
        ]
        "al-15-contextual" = ["microsoft.authorization/policyassignments/write"]
        "al-22-contextual" = [
          "microsoft.compute/disks/begingetaccess/action", "microsoft.compute/snapshots/begingetaccess/action",
          "microsoft.compute/restorepointcollections/restorepoints/retrievesasuris/action",
          "microsoft.compute/restorepointcollections/restorepoints/diskrestorepoints/begingetaccess/action",
          "microsoft.compute/virtualmachinescalesets/disks/begingetaccess/action",
        ]
        "al-23-contextual" = [
          "microsoft.containerservice/managedclusters/listclusteradmincredential/action",
          "microsoft.containerservice/managedclusters/accessprofiles/listcredential/action",
          "microsoft.containerservice/managedclusters/runcommand/action",
          "microsoft.containerinstance/containergroups/containers/exec/action", "microsoft.app/containerapps/exec/action",
        ]
        "al-24-immediate" = [
          "microsoft.recoveryservices/vaults/delete",
          "microsoft.recoveryservices/vaults/backupfabrics/protectioncontainers/protecteditems/delete",
          "microsoft.dataprotection/backupvaults/delete",
          "microsoft.dataprotection/backupvaults/backupinstances/delete",
        ]
        "al-24-contextual" = [
          "microsoft.recoveryservices/vaults/backupconfig/write", "microsoft.recoveryservices/vaults/write",
          "microsoft.dataprotection/backupvaults/write",
        ]
        "al-25-immediate" = [
          "microsoft.keyvault/vaults/delete", "microsoft.keyvault/locations/deletedvaults/purge/action",
          "microsoft.keyvault/managedhsms/delete",
        ]
        "al-25-contextual" = ["microsoft.keyvault/vaults/accesspolicies/write"]
        "al-26-contextual" = ["microsoft.managedidentity/userassignedidentities/federatedidentitycredentials/write"]
        "al-27-immediate" = [
          "microsoft.managedservices/registrationassignments/write",
          "microsoft.managedservices/registrationdefinitions/write",
        ]
        "al-28-standard" = [
          "microsoft.automation/automationaccounts/runbooks/write",
          "microsoft.automation/automationaccounts/runbooks/publish/action",
          "microsoft.automation/automationaccounts/webhooks/write", "microsoft.resources/deploymentscripts/write",
        ]
        "al-29-standard" = [
          "microsoft.documentdb/databaseaccounts/listkeys/action",
          "microsoft.documentdb/databaseaccounts/regeneratekey/action", "microsoft.cache/redis/listkeys/action",
          "microsoft.servicebus/namespaces/authorizationrules/listkeys/action",
          "microsoft.eventhub/namespaces/authorizationrules/listkeys/action",
          "microsoft.containerregistry/registries/listcredentials/action", "microsoft.network/connections/sharedkey/action",
          "microsoft.network/vpngateways/vpnconnections/vpnlinkconnections/sharedkeys/default/listsharedkey/action",
          "microsoft.devices/iothubs/listkeys/action", "microsoft.devices/iothubs/iothubkeys/listkeys/action",
          "microsoft.devices/provisioningservices/listkeys/action", "microsoft.devices/provisioningservices/keys/listkeys/action",
        ]
        "al-30-immediate" = [
          "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/delete",
          "microsoft.network/frontdoorwebapplicationfirewallpolicies/delete",
          "microsoft.network/azurefirewalls/delete", "microsoft.network/firewallpolicies/delete",
        ]
        "al-30-contextual" = [
          "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/write",
          "microsoft.network/frontdoorwebapplicationfirewallpolicies/write", "microsoft.network/firewallpolicies/write",
        ]
        "al-32-immediate" = [
          "microsoft.operationalinsights/workspaces/delete", "microsoft.operationalinsights/workspaces/purge/action",
          "microsoft.insights/datacollectionrules/delete", "microsoft.insights/datacollectionruleassociations/delete",
        ]
        "al-32-contextual" = [
          "microsoft.operationalinsights/workspaces/write", "microsoft.operationalinsights/workspaces/tables/write",
        ]
      } : toset([for op in output.dine_baseline.rules[k].operations : lower(op)]) == toset(ops)
    ])
    error_message = "Extended and split controls must hold exactly the operations of the control table."
  }
}

run "default_routing" {
  command = plan

  assert {
    condition = alltrue([
      for k, a in azapi_resource.mandatory : a.body.properties.actions.actionGroups[0].actionGroupId == (
        endswith(k, "-immediate") ? var.critical_action_group_id :
        endswith(k, "-contextual") ? var.fdai_webhook_action_group_id : var.medium_action_group_id
      )
    ])
    error_message = "immediate -> critical, contextual -> FDAI filter, standard -> medium."
  }

  assert {
    condition = toset([for k, v in output.action_group_routes : k if v == "critical"]) == toset([
      "al-07-immediate", "al-12-immediate", "al-14-immediate", "al-15-immediate", "al-17-immediate", "al-18-immediate",
      "al-24-immediate", "al-25-immediate", "al-27-immediate", "al-30-immediate", "al-32-immediate",
    ])
    error_message = "Only the unconditional High rules may page critical directly."
  }

  assert {
    condition = toset([for k, v in output.action_group_routes : k if v == "medium"]) == toset([
      "al-03-standard", "al-05-standard", "al-09-standard", "al-11-standard", "al-13-standard", "al-16-standard",
      "al-21-standard", "al-28-standard", "al-29-standard",
    ])
    error_message = "Only the Medium controls may route to the medium Action Group."
  }

  assert {
    condition = alltrue([
      for k, a in azapi_resource.mandatory : (
        a.body.properties.actions.actionGroups[0].webhookProperties.fdai_control_key == k &&
        startswith(a.body.properties.actions.actionGroups[0].webhookProperties.fdai_control_id, "fdai.mon.al-") &&
        a.body.properties.actions.actionGroups[0].webhookProperties.fdai_route == output.action_group_routes[k]
      )
    ])
    error_message = "Every rule must forward its control id, rule key, and route as webhook properties."
  }
}

run "contextual_high_direct_sms" {
  command = plan

  variables {
    direct_sms_for_contextual_high = true
  }

  assert {
    condition = alltrue([
      for k, a in azapi_resource.mandatory : a.body.properties.actions.actionGroups[0].actionGroupId == (
        endswith(k, "-standard") ? var.medium_action_group_id : var.critical_action_group_id
      )
    ])
    error_message = "direct_sms_for_contextual_high = true must page critical for every High rule and leave Medium rules unchanged."
  }
}

run "al17_al18_native_demoted_to_medium" {
  command = plan

  variables {
    native_unfiltered_al17_al18_to_critical = false
  }

  assert {
    condition = alltrue([
      for k in ["al-17-immediate", "al-18-immediate"] :
      azapi_resource.mandatory[k].body.properties.actions.actionGroups[0].actionGroupId == var.medium_action_group_id
    ])
    error_message = "native_unfiltered_al17_al18_to_critical = false must route unfiltered native AL-17/AL-18 alerts to the medium Action Group."
  }

  assert {
    condition     = azapi_resource.mandatory["al-12-immediate"].body.properties.actions.actionGroups[0].actionGroupId == var.critical_action_group_id
    error_message = "Other unconditional High controls must still page critical."
  }
}

run "intake_group_is_added_next_to_the_notifying_group" {
  command = plan

  variables {
    additional_action_group_ids = [
      "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-intake",
      # Already the notifying group of contextual rules once delivery is verified: must not repeat.
      var.fdai_webhook_action_group_id,
    ]
  }

  assert {
    condition = alltrue([
      for r in azapi_resource.mandatory : (
        length(r.body.properties.actions.actionGroups) == length(distinct([for g in r.body.properties.actions.actionGroups : g.actionGroupId])) &&
        endswith(r.body.properties.actions.actionGroups[1].actionGroupId, "ag-intake") || endswith(r.body.properties.actions.actionGroups[0].actionGroupId, "ag-webhook")
      )
    ])
    error_message = "Every rule keeps its notifying group first and adds the intake exactly once."
  }
}
