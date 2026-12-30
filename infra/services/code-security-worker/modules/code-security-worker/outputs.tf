# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "id" { value = azurerm_container_app.worker.id }
output "name" { value = azurerm_container_app.worker.name }
output "latest_revision_name" { value = azurerm_container_app.worker.latest_revision_name }
