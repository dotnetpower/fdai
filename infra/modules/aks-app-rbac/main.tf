# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# The right to restart apps in one AKS cluster, to change how many copies of them run, and to return them to
# an earlier version. Kubernetes keeps the versions as replica sets.
#
# The built-in writer role of AKS also reads secrets and changes every other object, so FDAI has its own.
# Whoever may write a Deployment can still name a secret in it. FDAI never does that: it writes only the
# restart note, the replica count, and a version that already ran.
locals {
  role_name = "FDAI AKS App Operator ${substr(sha256(lower(var.cluster_id)), 0, 8)}"
}

resource "azurerm_role_definition" "aks_app_operator" {
  name        = local.role_name
  scope       = var.cluster_id
  description = "Restart apps in one AKS cluster, change their replica count, and return them to an earlier version. No access to secrets."

  permissions {
    actions = [
      "Microsoft.ContainerService/managedClusters/read",
      "Microsoft.ContainerService/managedClusters/listClusterUserCredential/action",
    ]
    data_actions = [
      "Microsoft.ContainerService/managedClusters/apps/deployments/read",
      "Microsoft.ContainerService/managedClusters/apps/deployments/write",
      "Microsoft.ContainerService/managedClusters/apps/replicasets/read",
      "Microsoft.ContainerService/managedClusters/autoscaling/horizontalpodautoscalers/read",
    ]
  }

  assignable_scopes = [var.cluster_id]
}

resource "azurerm_role_assignment" "aks_app_operator" {
  scope              = var.cluster_id
  role_definition_id = azurerm_role_definition.aks_app_operator.role_definition_resource_id
  principal_id       = var.executor_principal_id
  principal_type     = "ServicePrincipal"
}
