# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# -----------------------------------------------------------------------
# Ops (hub) layer composition. Names follow the same CAF pattern as the app
# config: <type>-<workload>-<env>-<region_short>.
# -----------------------------------------------------------------------

locals {
  suffix                 = "${var.workload}-${var.env}-${var.region_short}"
  runner_vm_name         = var.runner_vm_name != "" ? var.runner_vm_name : "vm-runner-${local.suffix}"
  runner_nic_name        = replace(local.runner_vm_name, "vm-runner-", "nic-runner-")
  ops_vnet_name          = var.ops_vnet_name != null ? var.ops_vnet_name : "vnet-${var.workload}-ops-${var.region_short}"
  ops_rg_name            = var.ops_resource_group_name != null ? var.ops_resource_group_name : "rg-${var.workload}-ops-${var.region_short}"
  ops_runner_subnet_name = coalesce(var.ops_runner_subnet_name, "snet-runner")
  ops_pe_subnet_name     = coalesce(var.ops_pe_subnet_name, "snet-pe")

  # Subnets default to quarters of the ops CIDR (a /24 yields two /26 blocks
  # plus room for a /26 Bastion subnet).
  runner_subnet_prefix = var.runner_subnet_prefix != null ? var.runner_subnet_prefix : cidrsubnet(var.ops_address_space, 2, 0)
  pe_subnet_prefix     = var.pe_subnet_prefix != null ? var.pe_subnet_prefix : cidrsubnet(var.ops_address_space, 2, 1)

  # FDAI tag taxonomy - same `fdai:` namespace as the app config (infra/main.tf).
  # The ops/hub layer is cross-vertical, so fdai:vertical is always 'shared'.
  tags = merge({
    "fdai:managed"    = "true"
    "fdai:workload"   = var.workload
    "fdai:env"        = var.env
    "fdai:layer"      = "ops-bootstrap"
    "fdai:managed-by" = "terraform"
    "fdai:vertical"   = "shared"
  }, var.additional_tags)
}

# -----------------------------------------------------------------------
# Ops resource group - separate from the app RG so it survives app rebuilds.
# -----------------------------------------------------------------------
resource "azurerm_resource_group" "ops" {
  name     = local.ops_rg_name
  location = var.region
  tags     = local.tags
}

# -----------------------------------------------------------------------
# Ops (hub) VNet - runner subnet + PE subnet. Peered to the app spoke VNet
# by the app config (which owns the spoke side).
# -----------------------------------------------------------------------
resource "azurerm_virtual_network" "ops" {
  name                = local.ops_vnet_name
  location            = var.region
  resource_group_name = azurerm_resource_group.ops.name
  address_space       = [var.ops_address_space]
  tags                = local.tags
}

resource "azurerm_subnet" "runner" {
  name                 = local.ops_runner_subnet_name
  resource_group_name  = azurerm_resource_group.ops.name
  virtual_network_name = azurerm_virtual_network.ops.name
  address_prefixes     = [local.runner_subnet_prefix]
}

# Defense-in-depth NSG on the runner subnet. The VM has no public IP so
# inbound from the internet is already unreachable; the explicit deny documents
# intent and lights up NSG flow logs. Outbound stays default-allowed (the
# runner needs GitHub + Azure + apt over 443/80).
resource "azurerm_network_security_group" "runner" {
  name                = "nsg-runner-${local.suffix}"
  location            = var.region
  resource_group_name = azurerm_resource_group.ops.name
  tags                = local.tags

  security_rule {
    name                       = "DenyInternetInbound"
    priority                   = 4000
    direction                  = "Inbound"
    access                     = "Deny"
    protocol                   = "*"
    source_port_range          = "*"
    destination_port_range     = "*"
    source_address_prefix      = "Internet"
    destination_address_prefix = "*"
  }
}

resource "azurerm_subnet_network_security_group_association" "runner" {
  subnet_id                 = azurerm_subnet.runner.id
  network_security_group_id = azurerm_network_security_group.runner.id
}

resource "azurerm_subnet" "pe" {
  # checkov:skip=CKV2_AZURE_31:This subnet contains only private-endpoint NICs; endpoint network policies are disabled by design.
  name                              = local.ops_pe_subnet_name
  resource_group_name               = azurerm_resource_group.ops.name
  virtual_network_name              = azurerm_virtual_network.ops.name
  address_prefixes                  = [local.pe_subnet_prefix]
  private_endpoint_network_policies = "Disabled"
}

# -----------------------------------------------------------------------
# Terraform remote-state storage. Created OUT OF BAND with `az` (control
# plane only) because terraform's post-create blob readiness poll cannot
# reach a private + key-disabled account from the operator laptop. See
# create-state-account.sh / README.md. Terraform only references it (data
# source). Genesis supplies the ARM reference directly because this data source
# also calls ListKeys, even when storage_use_azuread is enabled.
# -----------------------------------------------------------------------
data "azurerm_storage_account" "state" {
  count = var.genesis_provider_context == null ? 1 : 0

  name                = var.state_storage_account_name
  resource_group_name = azurerm_resource_group.ops.name
}

moved {
  from = data.azurerm_storage_account.state
  to   = data.azurerm_storage_account.state[0]
}

locals {
  state_account_id   = var.genesis_provider_context == null ? data.azurerm_storage_account.state[0].id : var.genesis_state_account_id
  state_account_name = var.genesis_provider_context == null ? data.azurerm_storage_account.state[0].name : var.state_storage_account_name
}

# The state container is created data-plane during the approved foundation
# phase (from the runner, inside the VNet, over the blob PE):
#   az storage container create --account-name <sa> --name tfstate --auth-mode login

# Blob private endpoint + privatelink.blob DNS, linked to the ops VNet so the
# runner resolves the state account privately.
module "state_blob_pe" {
  source                = "../modules/private-endpoint"
  name                  = "pep-st-${local.suffix}"
  location              = var.region
  resource_group_name   = azurerm_resource_group.ops.name
  subnet_id             = azurerm_subnet.pe.id
  vnet_id               = azurerm_virtual_network.ops.id
  target_resource_id    = local.state_account_id
  subresource_name      = "blob"
  private_dns_zone_name = "privatelink.blob.core.windows.net"
  tags                  = local.tags
}

module "deploy_runner_identity" {
  source              = "../modules/identity/user-assigned-mi"
  name                = "id-${local.suffix}-deploy"
  resource_group_name = azurerm_resource_group.ops.name
  location            = var.region
  tags                = merge(local.tags, { "fdai:component" = "deploy-runner" })
}

# -----------------------------------------------------------------------
# Self-hosted deploy runner - the only host with line-of-sight to the app's
# private endpoints. The stable deploy UAMI authenticates Terraform to Azure;
# a legacy system identity is not retained after the reviewed migration window.
# No public IP (reach via Bastion / az vm run-command / serial console).
# -----------------------------------------------------------------------
# The runner NIC is protected by azurerm_network_security_group.runner through
# the runner subnet association above. Trivy does not resolve that relationship
# through the conditional count expression.
#trivy:ignore:AZU-0068
resource "azurerm_network_interface" "runner" {
  count               = var.create_runner_vm ? 1 : 0
  name                = local.runner_nic_name
  location            = var.region
  resource_group_name = azurerm_resource_group.ops.name
  tags                = local.tags

  ip_configuration {
    name                          = "internal"
    subnet_id                     = azurerm_subnet.runner.id
    private_ip_address_allocation = "Dynamic"
  }
}

resource "azurerm_linux_virtual_machine" "runner" {
  # checkov:skip=CKV_AZURE_50:The runner declares no virtual_machine_extension resource; cloud-init performs bounded bootstrap.
  count               = var.create_runner_vm ? 1 : 0
  name                = local.runner_vm_name
  location            = var.region
  resource_group_name = azurerm_resource_group.ops.name
  size                = var.runner_vm_size
  admin_username      = var.runner_admin_username
  network_interface_ids = [
    azurerm_network_interface.runner[0].id,
  ]
  tags = local.tags

  identity {
    type         = "UserAssigned"
    identity_ids = [module.deploy_runner_identity.resource_id]
  }

  admin_ssh_key {
    username   = var.runner_admin_username
    public_key = var.runner_ssh_public_key
  }

  encryption_at_host_enabled = var.runner_encryption_at_host_enabled

  # Some tenants enforce platform-managed guest patching on every Linux VM. Declaring
  # the observed selection keeps the post-apply plan zero-change; an empty selection
  # preserves the provider default.
  patch_mode                                             = var.runner_patch_mode
  bypass_platform_safety_checks_on_user_schedule_enabled = var.runner_patch_mode == "AutomaticByPlatform" ? var.runner_bypass_platform_safety_checks : null

  os_disk {
    caching = "ReadOnly"
    # Azure requires a storage type in the VM model, but Local placement creates
    # no managed OS disk for tenant policy to downgrade.
    storage_account_type = "Standard_LRS"

    diff_disk_settings {
      option    = "Local"
      placement = "ResourceDisk"
    }
  }

  # Managed boot diagnostics (serial console + screenshot) for a no-public-IP
  # VM you can only reach out-of-band.
  boot_diagnostics {}

  source_image_id = var.runner_bootstrap_mode == "offline" ? var.runner_source_image_id : null

  dynamic "source_image_reference" {
    for_each = var.runner_bootstrap_mode == "online" ? [1] : []

    content {
      publisher = "Canonical"
      offer     = "ubuntu-24_04-lts"
      sku       = "server"
      version   = var.runner_marketplace_image_version
    }
  }

  custom_data = var.runner_bootstrap_mode == "offline" ? null : base64encode(
    var.runner_bootstrap_script != "" ? var.runner_bootstrap_script : templatefile("${path.module}/runner-cloud-init.yaml.tftpl", {
      runner_parallelism = var.runner_parallelism
      runner_url         = var.github_runner_url
      runner_token       = var.github_runner_token
      runner_user        = var.runner_admin_username
    })
  )

  # Do not replace the runner when an adopted image reference or cloud-init
  # differs: replacement destroys the registered GitHub runner and any
  # in-flight job. Re-provision deliberately (taint) after a reviewed cutover.
  lifecycle {
    ignore_changes = [custom_data, source_image_id, source_image_reference]

    precondition {
      condition     = var.runner_auto_shutdown_time == ""
      error_message = "runner_auto_shutdown_time must be empty when the runner uses an ephemeral OS disk because deallocation resets the runner registration."
    }
  }
}

# -----------------------------------------------------------------------
# Runner permissions:
#   - Contributor on the app RG so terraform can create/replace app resources.
#   - Storage Blob Data Contributor on the state account for remote-state I/O.
# Key Vault Secrets Officer on the app KV is granted by the app config
# (the KV lives there and may not exist at bootstrap time); the app config
# consumes runner_principal_id from this layer's output.
# -----------------------------------------------------------------------
data "azurerm_resource_group" "app" {
  count = var.enable_deploy_identity_roles && var.genesis_provider_context == null ? 1 : 0
  name  = var.app_resource_group_name
}

data "azurerm_subscription" "current" {}

data "azurerm_role_definition" "subscription_observation" {
  for_each = toset([
    "Cost Management Reader",
    "Monitoring Reader",
    "Reader",
  ])

  name  = each.value
  scope = data.azurerm_subscription.current.id
}

locals {
  app_resource_group_id = var.enable_deploy_identity_roles ? (
    var.genesis_provider_context != null
    ? var.genesis_app_resource_group_id
    : data.azurerm_resource_group.app[0].id
  ) : null
  deploy_runner_role_manifest = var.enable_deploy_identity_roles ? {
    app_contributor = {
      role_definition_name = "Contributor"
      scope                = local.app_resource_group_id
    }
    app_user_access_administrator = {
      role_definition_name = "User Access Administrator"
      scope                = local.app_resource_group_id
    }
    ops_network_contributor = {
      role_definition_name = "Network Contributor"
      scope                = azurerm_resource_group.ops.id
    }
    state_blob_data_contributor = {
      role_definition_name = "Storage Blob Data Contributor"
      scope                = local.state_account_id
    }
    subscription_eventgrid_contributor = {
      role_definition_name = "EventGrid Contributor"
      scope                = data.azurerm_subscription.current.id
    }
    subscription_cognitive_services_contributor = {
      role_definition_name = "Cognitive Services Contributor"
      scope                = data.azurerm_subscription.current.id
    }
    subscription_reader = {
      role_definition_name = "Reader"
      scope                = data.azurerm_subscription.current.id
    }
    subscription_observation_role_delegate = {
      role_definition_name = "Role Based Access Control Administrator"
      scope                = data.azurerm_subscription.current.id
    }
  } : {}
  subscription_observation_role_ids = sort([
    for role in data.azurerm_role_definition.subscription_observation : basename(role.role_definition_id)
  ])
  subscription_observation_role_condition = <<-EOT
    (
      (!(ActionMatches{'Microsoft.Authorization/roleAssignments/write'}))
      OR
      (
        @Request[Microsoft.Authorization/roleAssignments:RoleDefinitionId] ForAnyOfAnyValues:GuidEquals {${join(", ", local.subscription_observation_role_ids)}}
        AND
        @Request[Microsoft.Authorization/roleAssignments:PrincipalType] ForAnyOfAnyValues:StringEqualsIgnoreCase {'ServicePrincipal'}
      )
    )
    AND
    (
      (!(ActionMatches{'Microsoft.Authorization/roleAssignments/delete'}))
      OR
      (
        @Resource[Microsoft.Authorization/roleAssignments:RoleDefinitionId] ForAnyOfAnyValues:GuidEquals {${join(", ", local.subscription_observation_role_ids)}}
        AND
        @Resource[Microsoft.Authorization/roleAssignments:PrincipalType] ForAnyOfAnyValues:StringEqualsIgnoreCase {'ServicePrincipal'}
      )
    )
  EOT
}

# Only the runner needs data-plane access to the state account (Storage Blob
# Data Contributor below). The bootstrap operator (laptop) reads the account
# via a control-plane data source only, so no laptop blob-data grant is issued
# - the tfstate (which carries secrets) stays reachable by the runner alone.
resource "azurerm_role_assignment" "runner_app_contributor" {
  count                = var.enable_deploy_identity_roles ? 1 : 0
  scope                = local.deploy_runner_role_manifest.app_contributor.scope
  role_definition_name = local.deploy_runner_role_manifest.app_contributor.role_definition_name
  principal_id         = module.deploy_runner_identity.principal_id
  principal_type       = "ServicePrincipal"
}

resource "azurerm_role_assignment" "runner_state_blob" {
  count                = var.enable_deploy_identity_roles ? 1 : 0
  scope                = local.deploy_runner_role_manifest.state_blob_data_contributor.scope
  role_definition_name = local.deploy_runner_role_manifest.state_blob_data_contributor.role_definition_name
  principal_id         = module.deploy_runner_identity.principal_id
  principal_type       = "ServicePrincipal"
}

# Network Contributor on the ops RG so the runner's app apply can create the
# hub->spoke VNet peering and the ops-side private DNS zone links (the app
# spoke VNet id only exists after that apply, so these cross into the ops RG).
resource "azurerm_role_assignment" "runner_ops_network" {
  count                = var.enable_deploy_identity_roles ? 1 : 0
  scope                = local.deploy_runner_role_manifest.ops_network_contributor.scope
  role_definition_name = local.deploy_runner_role_manifest.ops_network_contributor.role_definition_name
  principal_id         = module.deploy_runner_identity.principal_id
  principal_type       = "ServicePrincipal"
}

# User Access Administrator on the app RG so the runner can manage the role
# assignments the app config declares (kv_officer_self grants the apply
# principal Key Vault Secrets Officer; the executor MI role bindings on ACR /
# Event Hubs / KV). Contributor alone lacks Microsoft.Authorization/* .
resource "azurerm_role_assignment" "runner_app_uaa" {
  count                = var.enable_deploy_identity_roles ? 1 : 0
  scope                = local.deploy_runner_role_manifest.app_user_access_administrator.scope
  role_definition_name = local.deploy_runner_role_manifest.app_user_access_administrator.role_definition_name
  principal_id         = module.deploy_runner_identity.principal_id
  principal_type       = "ServicePrincipal"
}

# Realtime inventory is a subscription-scoped Event Grid subscription. Keep
# the runner's permission narrower than subscription Contributor: this built-in
# role can manage Event Grid subscriptions but cannot mutate target resources.
resource "azurerm_role_assignment" "runner_eventgrid_contributor" {
  count                = var.enable_deploy_identity_roles ? 1 : 0
  name                 = uuidv5("url", "fdai.runner-eventgrid:${data.azurerm_subscription.current.id}:${module.deploy_runner_identity.principal_id}")
  scope                = local.deploy_runner_role_manifest.subscription_eventgrid_contributor.scope
  role_definition_name = local.deploy_runner_role_manifest.subscription_eventgrid_contributor.role_definition_name
  principal_id         = module.deploy_runner_identity.principal_id
  principal_type       = "ServicePrincipal"
}

# Model resolution checks this exact role on the target subscription before
# producing deployable capabilities. Keep model provisioning distinct from the
# conditional delegation grant below.
resource "azurerm_role_assignment" "runner_cognitive_services_contributor" {
  count                = var.enable_deploy_identity_roles ? 1 : 0
  name                 = uuidv5("url", "fdai.runner-cognitive-services:${data.azurerm_subscription.current.id}:${module.deploy_runner_identity.principal_id}")
  scope                = local.deploy_runner_role_manifest.subscription_cognitive_services_contributor.scope
  role_definition_name = local.deploy_runner_role_manifest.subscription_cognitive_services_contributor.role_definition_name
  principal_id         = module.deploy_runner_identity.principal_id
  principal_type       = "ServicePrincipal"
}

# The platform creates read-only inventory and RCA role assignments at subscription
# scope. Give the deploy identity subscription read access and delegate only those
# three read roles to service principals; it cannot assign Owner, Contributor, or
# another privileged administrator role.
resource "azurerm_role_assignment" "runner_subscription_reader" {
  count                = var.enable_deploy_identity_roles ? 1 : 0
  name                 = uuidv5("url", "fdai.runner-reader:${data.azurerm_subscription.current.id}:${module.deploy_runner_identity.principal_id}")
  scope                = local.deploy_runner_role_manifest.subscription_reader.scope
  role_definition_name = local.deploy_runner_role_manifest.subscription_reader.role_definition_name
  principal_id         = module.deploy_runner_identity.principal_id
  principal_type       = "ServicePrincipal"
}

resource "azurerm_role_assignment" "runner_subscription_observation_role_delegate" {
  count                = var.enable_deploy_identity_roles ? 1 : 0
  name                 = uuidv5("url", "fdai.runner-observation-role-delegate:${data.azurerm_subscription.current.id}:${module.deploy_runner_identity.principal_id}")
  scope                = local.deploy_runner_role_manifest.subscription_observation_role_delegate.scope
  role_definition_name = local.deploy_runner_role_manifest.subscription_observation_role_delegate.role_definition_name
  principal_id         = module.deploy_runner_identity.principal_id
  principal_type       = "ServicePrincipal"
  condition_version    = "2.0"
  condition            = local.subscription_observation_role_condition
}

# Optional delete protection on the state account. Standard FDAI profiles keep
# it disabled so the complete environment can be torn down and recreated.
resource "azurerm_management_lock" "state" {
  count      = var.enable_state_lock ? 1 : 0
  name       = "lock-tfstate-${local.suffix}"
  scope      = local.state_account_id
  lock_level = "CanNotDelete"
  notes      = "Protects the terraform remote-state account from accidental deletion."
}

# Opt-in daily auto-shutdown for the runner VM to cut idle cost. Start it again
# (az vm start / teardown-env.sh runner-start) before a CI run.
resource "azurerm_dev_test_global_vm_shutdown_schedule" "runner" {
  count              = var.create_runner_vm && var.runner_auto_shutdown_time != "" ? 1 : 0
  virtual_machine_id = azurerm_linux_virtual_machine.runner[0].id
  location           = var.region
  enabled            = true

  daily_recurrence_time = var.runner_auto_shutdown_time
  timezone              = var.runner_auto_shutdown_timezone

  notification_settings {
    enabled = false
  }
}
