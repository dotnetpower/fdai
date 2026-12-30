# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "cluster_id" {
  description = "ARM resource id of the AKS cluster. It needs Entra sign-in and Azure RBAC for Kubernetes."
  type        = string

  validation {
    condition     = can(regex("(?i)^/subscriptions/[^/]+/resourceGroups/[^/]+/providers/Microsoft.ContainerService/managedClusters/[^/]+$", var.cluster_id))
    error_message = "cluster_id must be an AKS cluster ARM resource id."
  }
}

variable "executor_principal_id" {
  description = "Object id of the executor user-assigned Managed Identity."
  type        = string
}
