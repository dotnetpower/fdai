# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "job_name" {
  value = azurerm_container_app_job.scaler.name
}

output "client_id" {
  description = "Value for the repository variable FDAI_CI_SCALER_CLIENT_ID."
  value       = azurerm_user_assigned_identity.scaler.client_id
}

output "tenant_id" {
  description = "Value for the repository variable FDAI_CI_SCALER_TENANT_ID."
  value       = azurerm_user_assigned_identity.scaler.tenant_id
}
