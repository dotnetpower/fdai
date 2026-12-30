# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Bootstrap layer inputs. Real values live in a gitignored bootstrap.tfvars
# (see bootstrap.tfvars.example). Never bake tenant/subscription values into
# these defaults - the repo stays customer-agnostic.

variable "genesis_provider_context" {
  description = "Explicit target for control-plane-only genesis composition. Supplying this pair disables automatic provider registration; null preserves standalone bootstrap's existing provider context and registration defaults."
  type = object({
    subscription_id = string
    tenant_id       = string
  })
  default = null

  validation {
    condition = var.genesis_provider_context == null ? true : alltrue([
      can(regex("^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$", var.genesis_provider_context.subscription_id)),
      can(regex("^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$", var.genesis_provider_context.tenant_id)),
    ])
    error_message = "genesis_provider_context must contain the verified subscription and tenant UUIDs."
  }
}

variable "genesis_state_account_id" {
  description = "ARM-managed state account reference supplied only with genesis_provider_context. Genesis skips the AzureRM account data source, which otherwise retrieves account keys."
  type        = string
  default     = null

  validation {
    condition = var.genesis_provider_context == null ? var.genesis_state_account_id == null : try(
      lower(var.genesis_state_account_id) == lower("/subscriptions/${var.genesis_provider_context.subscription_id}/resourceGroups/rg-${var.workload}-ops-${var.region_short}/providers/Microsoft.Storage/storageAccounts/${var.state_storage_account_name}"),
      false
    )
    error_message = "Genesis requires the exact state account ARM ID in its configured subscription and ops group; standalone bootstrap must omit it."
  }
}

variable "genesis_app_resource_group_id" {
  description = "ARM-managed application resource-group reference supplied only with genesis_provider_context. Genesis skips the plan-time group lookup because the same root creates that group."
  type        = string
  default     = null

  validation {
    condition = var.genesis_provider_context == null ? var.genesis_app_resource_group_id == null : try(
      lower(var.genesis_app_resource_group_id) == lower("/subscriptions/${var.genesis_provider_context.subscription_id}/resourceGroups/${var.app_resource_group_name}"),
      false
    )
    error_message = "Genesis requires the exact application resource-group ARM ID in its configured subscription; standalone bootstrap must omit it."
  }
}

variable "workload" {
  description = "Workload short name used in every resource name (e.g. fdai)."
  type        = string
  default     = "fdai"
}

variable "env" {
  description = "Environment slug (dev | staging | prod)."
  type        = string
}

variable "region" {
  description = "Azure region for every ops resource (e.g. koreacentral)."
  type        = string
}

variable "region_short" {
  description = "Short region token used in names (e.g. krc)."
  type        = string
}

variable "app_resource_group_name" {
  description = "The app deploy's resource group (rg-<workload>-<env>-<region_short>). The stable deploy UAMI gets Contributor here."
  type        = string
}

variable "ops_address_space" {
  description = "Address space for the ops (hub) VNet. Must NOT overlap the app spoke VNet. Default is a /24."
  type        = string
  default     = "10.70.0.0/24"

  validation {
    condition = (
      can(cidrsubnet(var.ops_address_space, 0, 0)) &&
      try(cidrsubnet(var.ops_address_space, 0, 0) == var.ops_address_space, false) &&
      can(regex("^(10\\.|172\\.(1[6-9]|2[0-9]|3[01])\\.|192\\.168\\.)", var.ops_address_space)) &&
      try(tonumber(split("/", var.ops_address_space)[1]) >= 16 && tonumber(split("/", var.ops_address_space)[1]) <= 26, false)
    )
    error_message = "ops_address_space must be a canonical RFC1918 private IPv4 CIDR between /16 and /26."
  }
}

variable "ops_vnet_name" {
  description = "Optional ops (hub) VNet name. Null keeps the generated vnet-<workload>-ops-<region_short> name."
  type        = string
  default     = null

  validation {
    condition     = var.ops_vnet_name == null || can(regex("^[A-Za-z0-9]([A-Za-z0-9._-]{0,62}[A-Za-z0-9])?$", var.ops_vnet_name))
    error_message = "ops_vnet_name must be null or 1-64 characters starting/ending with alphanumeric ([A-Za-z0-9._-])."
  }
}

variable "ops_resource_group_name" {
  description = "Optional ops (hub) resource group name. Null keeps rg-<workload>-ops-<region_short>."
  type        = string
  default     = null

  validation {
    condition     = var.ops_resource_group_name == null || can(regex("^[A-Za-z0-9][A-Za-z0-9._()-]{0,88}[A-Za-z0-9_()-]$", var.ops_resource_group_name))
    error_message = "ops_resource_group_name must be null or a valid Azure resource group name (2-90 chars, no trailing period)."
  }
}

variable "ops_runner_subnet_name" {
  description = "Optional runner subnet name inside the ops VNet. Null keeps 'snet-runner'."
  type        = string
  default     = null

  validation {
    condition     = var.ops_runner_subnet_name == null || can(regex("^[A-Za-z0-9]([A-Za-z0-9._-]{0,78}[A-Za-z0-9])?$", var.ops_runner_subnet_name))
    error_message = "ops_runner_subnet_name must be null or a valid Azure subnet name (1-80 chars, alphanumeric start/end)."
  }
}

variable "ops_pe_subnet_name" {
  description = "Optional private-endpoint subnet name inside the ops VNet. Null keeps 'snet-pe'."
  type        = string
  default     = null

  validation {
    condition     = var.ops_pe_subnet_name == null || can(regex("^[A-Za-z0-9]([A-Za-z0-9._-]{0,78}[A-Za-z0-9])?$", var.ops_pe_subnet_name))
    error_message = "ops_pe_subnet_name must be null or a valid Azure subnet name (1-80 chars, alphanumeric start/end)."
  }
}

variable "runner_subnet_prefix" {
  description = "Subnet prefix for the runner VM NIC inside the ops VNet. Null derives the first quarter of ops_address_space."
  type        = string
  default     = null
}

variable "pe_subnet_prefix" {
  description = "Subnet prefix for the state-storage private endpoint inside the ops VNet. Null derives the second quarter of ops_address_space."
  type        = string
  default     = null
}

variable "enable_bastion" {
  description = "Create an explicit Standard Bastion native-tunnel path for private runner enrollment and state handoff. False preserves the existing topology and cost."
  type        = bool
  default     = false
}

variable "bastion_subnet_prefix" {
  description = "Dedicated /26 AzureBastionSubnet prefix inside the ops VNet. Required only when enable_bastion is true."
  type        = string
  default     = null

  validation {
    condition = var.enable_bastion ? try(
      tonumber(split("/", var.bastion_subnet_prefix)[1]) <= 26,
      false
    ) : var.bastion_subnet_prefix == null
    error_message = "Bastion requires a supplied /26-or-larger subnet; disabled Bastion must omit the prefix."
  }
}

variable "state_container_name" {
  description = "Blob container that holds the app's terraform state."
  type        = string
  default     = "tfstate"
}

variable "state_storage_account_name" {
  description = "Name of the terraform remote-state storage account. Created OUT OF BAND with `az` (see create-state-account.sh) because a private + key-disabled account cannot complete terraform's data-plane readiness poll from the operator laptop. Terraform references it via data source only."
  type        = string
}

variable "runner_vm_size" {
  description = "Runner VM size. The default provides sustained CPU and a local resource SSD for the ephemeral OS disk."
  type        = string
  default     = "Standard_D8ds_v5"
}

variable "runner_vm_name" {
  description = "Existing promoted runner VM name to manage after a reviewed blue/green cutover. Leave empty to use the canonical vm-runner-<workload>-<env>-<region_short> name."
  type        = string
  default     = ""

  validation {
    condition = var.runner_vm_name == "" || can(regex(
      "^vm-runner-[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$",
      var.runner_vm_name
    ))
    error_message = "runner_vm_name must be empty or a lowercase Azure VM name beginning with vm-runner-."
  }
}

variable "runner_bootstrap_mode" {
  description = "Runner bootstrap source: online preserves marketplace Ubuntu and network cloud-init; offline uses a prebuilt image without cloud-init or GitHub registration."
  type        = string
  default     = "online"

  validation {
    condition     = contains(["online", "offline"], var.runner_bootstrap_mode)
    error_message = "runner_bootstrap_mode must be online or offline."
  }
}

variable "runner_source_image_id" {
  description = "Pinned Azure managed image or gallery image-version resource ID for offline bootstrap. The generalized Linux image must already contain Azure CLI, Terraform, and runner tooling compatible with the ephemeral OS disk. Leave null in online mode."
  type        = string
  default     = null

  validation {
    condition     = var.runner_bootstrap_mode == "offline" ? var.runner_source_image_id != null : var.runner_source_image_id == null
    error_message = "runner_source_image_id is required in offline mode and must be null in online mode."
  }

  validation {
    condition = var.runner_source_image_id == null ? true : (
      can(regex(
        "(?i)^/subscriptions/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/resourceGroups/[a-z0-9_().-]+/providers/Microsoft\\.Compute/(images/[a-z0-9_][a-z0-9_.-]*|galleries/[a-z0-9_][a-z0-9_.-]*/images/[a-z0-9_][a-z0-9_.-]*/versions/[0-9]+\\.[0-9]+\\.[0-9]+)$",
        var.runner_source_image_id
      )) &&
      !endswith(lower(var.runner_source_image_id), "/latest")
    )
    error_message = "runner_source_image_id must be a full Azure managed image or numeric gallery image-version resource ID; latest, unversioned galleries, and URLs are not allowed."
  }
}

variable "runner_marketplace_image_version" {
  description = "Exact Canonical Ubuntu 24.04 server image version for online bootstrap. Leave latest only for legacy standalone bootstrap."
  type        = string
  default     = "latest"

  validation {
    condition     = var.runner_bootstrap_mode != "online" || can(regex("^([0-9]+\\.)+[0-9]+$|^latest$", var.runner_marketplace_image_version))
    error_message = "runner_marketplace_image_version must be latest or an exact numeric version in online mode."
  }
}

variable "runner_bootstrap_script" {
  description = "Optional exact online bootstrap script. Genesis supplies a checksum-pinned script; legacy standalone bootstrap uses the built-in cloud-init template."
  type        = string
  default     = ""
  sensitive   = true
}

variable "runner_parallelism" {
  description = "Number of independent GitHub Actions runner slots registered on the runner VM. Slots share the VM managed identity but use separate work directories."
  type        = number
  default     = 1

  validation {
    condition     = var.runner_parallelism >= 1 && var.runner_parallelism <= 5 && floor(var.runner_parallelism) == var.runner_parallelism
    error_message = "runner_parallelism must be an integer from 1 through 5."
  }
}

variable "runner_admin_username" {
  description = "Admin username on the runner VM (SSH is key-only; no public IP)."
  type        = string
  default     = "fdairunner"

  validation {
    condition     = can(regex("^[a-z_][a-z0-9_-]{0,30}$", var.runner_admin_username))
    error_message = "runner_admin_username must be a valid lowercase Linux username of at most 31 characters."
  }
}

variable "runner_ssh_public_key" {
  description = "SSH public key for the runner admin user. Required by Azure even though the VM has no public IP (access is via Bastion / run-command / serial console)."
  type        = string
}

variable "create_runner_vm" {
  description = "Create the self-hosted runner VM. Set false to provision only the state backend + networking first."
  type        = bool
  default     = true
}

variable "enable_deploy_identity_roles" {
  description = "Assign the stable deploy UAMI role manifest independently of runner VM creation. Set false only before the app resource group exists."
  type        = bool
  default     = true
}

variable "github_runner_url" {
  description = "GitHub repo URL the self-hosted runner registers against (e.g. https://github.com/<owner>/<repo>). Empty leaves the runner unregistered for manual registration. Must be empty in offline bootstrap mode."
  type        = string
  default     = ""

  validation {
    condition     = var.runner_bootstrap_mode != "offline" || var.github_runner_url == ""
    error_message = "github_runner_url must be empty in offline bootstrap mode."
  }
}

variable "github_runner_token" {
  description = "Short-lived GitHub Actions runner registration token. Leave empty and register manually if you prefer not to pass it through terraform. Must be empty in offline bootstrap mode. NEVER commit a populated value."
  type        = string
  default     = ""
  sensitive   = true

  validation {
    condition     = var.runner_bootstrap_mode != "offline" || var.github_runner_token == ""
    error_message = "github_runner_token must be empty in offline bootstrap mode."
  }
}

variable "additional_tags" {
  description = "Extra tags merged onto every ops resource."
  type        = map(string)
  default     = {}
}

variable "enable_state_lock" {
  description = "Optionally place a CanNotDelete lock on the Terraform state storage account. Standard FDAI profiles keep this false so full teardown remains available."
  type        = bool
  default     = false
}

variable "runner_auto_shutdown_time" {
  description = "Daily auto-shutdown time for a managed-OS runner. The ephemeral runner profile requires this to remain empty because deallocation resets the OS and runner registration."
  type        = string
  default     = ""
}

variable "runner_auto_shutdown_timezone" {
  description = "Timezone for runner_auto_shutdown_time (e.g. 'Korea Standard Time', 'UTC')."
  type        = string
  default     = "UTC"
}

variable "operations_public_ip_tags" {
  description = "Exact observed policy-owned tags for the operations public IPs. Empty preserves the default; any selection requires a reviewed plan."
  type        = map(string)
  default     = {}
  nullable    = false

  validation {
    condition     = length(var.operations_public_ip_tags) == 0 || try(length(var.operations_public_ip_tags) == 1 && var.operations_public_ip_tags["FirstPartyUsage"] == "/Unprivileged", false)
    error_message = "operations_public_ip_tags must be empty or exactly FirstPartyUsage=/Unprivileged."
  }
}

variable "enable_public_egress" {
  description = "Give the runner subnet outbound internet through a NAT gateway and one static public IP. Default true: the self-hosted GitHub runner registers over the internet and terraform reaches management.azure.com and login.microsoftonline.com directly. Set false for a closed network, where the host is a jumpbox rather than a GitHub runner and the tenant supplies its own approved path to the Azure management and identity planes (Private Link or a hub route). Turning it off removes the only outbound path this layer creates; nothing else here substitutes for it."
  type        = bool
  default     = true
}

variable "runner_encryption_at_host_enabled" {
  description = "Encrypt the runner's ephemeral OS disk and caches at the host. Register the Microsoft.Compute/EncryptionAtHost feature on the subscription first; without it Azure refuses the VM."
  type        = bool
  default     = false
  nullable    = false
}

variable "runner_patch_mode" {
  description = "Exact observed guest patch mode for the runner VM. Empty preserves the provider default; any selection requires a reviewed plan."
  type        = string
  default     = null

  validation {
    condition     = var.runner_patch_mode == null || contains(["ImageDefault", "AutomaticByPlatform"], coalesce(var.runner_patch_mode, "ImageDefault"))
    error_message = "runner_patch_mode must be null, ImageDefault or AutomaticByPlatform."
  }
}

variable "runner_bypass_platform_safety_checks" {
  description = "Exact observed platform-safety-check bypass for platform-managed runner patching."
  type        = bool
  default     = false
  nullable    = false
}
