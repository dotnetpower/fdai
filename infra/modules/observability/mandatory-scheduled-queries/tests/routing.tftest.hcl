# Offline mock plans for mandatory Scheduled Query Rules routing and AOAI dynamic metric alerts.
# Run: terraform -chdir=infra/modules/observability/mandatory-scheduled-queries test

mock_provider "azurerm" {}

variables {
  resource_group_name        = "rg-fdai-test"
  location                   = "koreacentral"
  log_analytics_workspace_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.OperationalInsights/workspaces/law-test"
  critical_action_group_id   = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-critical"
  medium_action_group_id     = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-medium"
  cicd_caller_allowlist      = ["sp-ci@example.invalid"]
  aoai_resource_ids = {
    core = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.CognitiveServices/accounts/aoai-test"
  }
}

run "pq02_split_and_filtered_al17_al18" {
  command = plan

  assert {
    condition = (
      one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["pq-02-config-network-slot-drift"].action[*].action_groups)[0] == var.critical_action_group_id &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["pq-02-config-network-slot-drift"].criteria[*].query), "| where CallerLower !in (ciCallers)")
    )
    error_message = "PQ-02 non-CI/CD callers must page the critical Action Group."
  }

  assert {
    condition = (
      one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["pq-02b-cicd-config-network-slot-drift"].action[*].action_groups)[0] == var.medium_action_group_id &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["pq-02b-cicd-config-network-slot-drift"].criteria[*].query), "| where CallerLower in (ciCallers)")
    )
    error_message = "PQ-02b CI/CD callers must route to the medium Action Group."
  }

  assert {
    condition = (
      one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["al-17-defender-free-downgrade"].action[*].action_groups)[0] == var.critical_action_group_id &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["al-17-defender-free-downgrade"].criteria[*].query), "MICROSOFT.SECURITY/PRICINGS/WRITE") &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["al-17-defender-free-downgrade"].criteria[*].query), "PricingTier =~ \"Free\"")
    )
    error_message = "AL-17 filtered KQL (pricingTier == Free) must page critical."
  }

  assert {
    condition = (
      one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["al-18-basic-auth-allow-true"].action[*].action_groups)[0] == var.critical_action_group_id &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["al-18-basic-auth-allow-true"].criteria[*].query), "BasicAuthAllow == true")
    )
    error_message = "AL-18 filtered KQL (allow == true) must page critical."
  }
}

run "every_rule_splits_alerts_by_actor_target_and_detail" {
  command = plan

  assert {
    condition = alltrue([
      for r in azurerm_monitor_scheduled_query_rules_alert_v2.mandatory :
      [for d in one(r.criteria).dimension : d.name] == ["FdaiActor", "FdaiTarget", "FdaiDetail"] &&
      alltrue([for d in one(r.criteria).dimension : d.operator == "Include" && d.values == tolist(["*"])]) &&
      strcontains(one(r.criteria).query, "| extend FdaiActor = tostring(")
    ])
    error_message = "Every rule must split its stateful alert, or one open alert hides the next actor."
  }

  assert {
    condition = (
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-01-entra-signin-anomaly"].criteria).query, "FdaiActor = tostring(tolower(Actor)), FdaiTarget = tostring(\"-\"), FdaiDetail = tostring(Signal)") &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-02-no-mfa-single-factor-signin"].criteria).query, "FdaiActor = tostring(tolower(Actor)), FdaiTarget = tostring(Target), FdaiDetail = tostring(AlertKind)")
    )
    error_message = "EX-01 and EX-02 must split by the signed-in user."
  }
}

run "ex10_401_429_dynamic_alert" {
  command = plan

  assert {
    condition     = length(azurerm_monitor_metric_alert.aoai_dynamic_auth_throttle_errors) == 1
    error_message = "EX-10 401/429 dynamic metric alert must exist per AOAI account."
  }

  assert {
    condition = alltrue([
      for c in azurerm_monitor_metric_alert.aoai_dynamic_auth_throttle_errors["core"].dynamic_criteria : (
        c.metric_name == "AzureOpenAIRequests" &&
        anytrue([for d in c.dimension : d.name == "StatusCode" && d.operator == "Include" && toset(d.values) == toset(["401", "429"])])
      )
    ])
    error_message = "EX-10 alert must use dynamic AzureOpenAIRequests filtered on StatusCode Include [401, 429]."
  }

  assert {
    condition     = one([for a in azurerm_monitor_metric_alert.aoai_dynamic_auth_throttle_errors["core"].action : a.action_group_id]) == var.critical_action_group_id
    error_message = "EX-10 401/429 alert must page the critical Action Group."
  }
}

run "extended_controls_ex12_to_ex15" {
  command = plan

  variables {
    mass_delete_threshold_10m = 7
  }

  assert {
    condition = alltrue([
      for k in [
        "ex-12-mass-resource-deletion",
        "ex-13-entra-privileged-role-assigned",
        "ex-14-admin-registered-mfa-or-tap",
        "ex-15-federation-or-cross-tenant-trust",
      ] : one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory[k].action[*].action_groups)[0] == var.critical_action_group_id
    ])
    error_message = "EX-12..EX-15 are High controls and must page the critical Action Group."
  }

  assert {
    condition     = strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-12-mass-resource-deletion"].criteria[*].query), "DeletedCount >= 7")
    error_message = "EX-12 must use the configured distinct-resource threshold."
  }

  assert {
    condition = (
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-13-entra-privileged-role-assigned"].criteria[*].query), "Global Administrator") &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-13-entra-privileged-role-assigned"].criteria[*].query), "!contains \"PIM activation\"") &&
      !strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-14-admin-registered-mfa-or-tap"].criteria[*].query), "user registered security info")
    )
    error_message = "EX-13 must skip PIM activations and EX-14 must never match self-service registration."
  }
}

run "mass_delete_threshold_of_one_is_rejected" {
  command = plan

  variables {
    mass_delete_threshold_10m = 1
  }

  expect_failures = [var.mass_delete_threshold_10m]
}

run "queries_follow_the_engine_allowlists_and_documented_schemas" {
  command = plan

  variables {
    allowed_key_callers         = ["Key-Reader@example.invalid"]
    allowed_observer_principals = ["00000000-0000-0000-0000-0000000000AA"]
    approved_slot_names         = ["Staging"]
  }

  assert {
    condition = (
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-03-listkeys-rbac-correlation"].criteria).query, "let keyCallers = dynamic([\"sp-ci@example.invalid\",\"key-reader@example.invalid\",\"00000000-0000-0000-0000-0000000000aa\"]);") &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-03-listkeys-rbac-correlation"].criteria).query, "isnotempty(RbacTimeOid) or (CallerLower !in (keyCallers)") &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["pq-02-config-network-slot-drift"].criteria).query, "let approvedSlots = dynamic([\"staging\"]);")
    )
    error_message = "Approved key readers and slots must reach the queries, and must never silence key reads after a role assignment."
  }

  assert {
    condition = (
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-09-kv-secret-new-caller-or-burst"].criteria).query, "(AzureDiagnostics") &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-09-kv-secret-new-caller-or-burst"].criteria).query, "(AZKVAuditLogs") &&
      !strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-01-entra-signin-anomaly"].criteria).query, "LocationDetails.countryOrRegion") &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-04-egress-unapproved-or-high-volume"].criteria).query, "column_ifexists(\"DestPublicIps\", \"\")")
    )
    error_message = "Both Key Vault tables must be read, and no query may read a column that the table does not have: validation is skipped, so Azure would accept a rule that never runs."
  }

  assert {
    condition = (
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["ex-02-no-mfa-single-factor-signin"].criteria).query, "BreakGlassFailedAttempt") &&
      strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["al-recon-failed-high-risk"].criteria).query, "\"config/list\"") &&
      !strcontains(one(azurerm_monitor_scheduled_query_rules_alert_v2.mandatory["pq-03a-non-cicd-app-deploy"].criteria).query, "config/web/write")
    )
    error_message = "Failed emergency sign-ins and app settings reads must alert; a configuration write is not a deployment."
  }
}
