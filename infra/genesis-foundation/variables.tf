# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "subscription_id" {
  description = "Explicit verified target subscription, shared by both root and bootstrap providers."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$", var.subscription_id))
    error_message = "subscription_id must be a UUID for the verified target."
  }
}

variable "tenant_id" {
  description = "Explicit verified target tenant, shared by both root and bootstrap providers."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$", var.tenant_id))
    error_message = "tenant_id must be a UUID for the verified target."
  }
}

variable "workload" {
  description = "Deployment-owned workload token used by the existing bootstrap CAF naming convention."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[a-z][a-z0-9]{1,11}$", var.workload))
    error_message = "workload must contain 2-12 lowercase letters or digits and start with a letter."
  }
}

variable "application_workload" {
  description = "Optional application-only CAF workload token. Null preserves the original name; changing it requires a new reviewed plan and never adopts an existing group."
  type        = string
  default     = null

  validation {
    condition     = var.application_workload == null ? true : can(regex("^[a-z][a-z0-9]{1,11}$", var.application_workload))
    error_message = "application_workload must be null or contain 2-12 lowercase letters or digits and start with a letter."
  }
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

variable "env" {
  description = "Deployment environment, independent of approval and runtime authority."
  type        = string
  nullable    = false

  validation {
    condition     = contains(["dev", "staging", "prod"], var.env)
    error_message = "env must be dev, staging, or prod."
  }
}

variable "execution_transport" {
  description = "Execution transport bound into the managed runner image and host attestation."
  type        = string
  default     = "github-actions"
  nullable    = false

  validation {
    condition     = contains(["manual", "github-actions"], var.execution_transport)
    error_message = "execution_transport must be manual or github-actions."
  }
}

variable "region" {
  description = "Explicit Azure public-cloud region for foundation resources. Availability and quota are external prerequisites."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[a-z][a-z0-9]+$", var.region))
    error_message = "region must be an Azure location token, not a display name."
  }
}

variable "region_short" {
  description = "Deployment-owned short region token used in CAF resource names."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[a-z][a-z0-9]{1,7}$", var.region_short))
    error_message = "region_short must contain 2-8 lowercase letters or digits and start with a letter."
  }
}

variable "state_storage_account_name" {
  description = "Globally unique state account name derived once by the installer and reused unchanged on resume. No random name is generated here."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[a-z0-9]{3,24}$", var.state_storage_account_name))
    error_message = "state_storage_account_name must contain 3-24 lowercase letters or digits."
  }
}

variable "state_retention_days" {
  description = "Blob and container soft-delete retention, configured through ARM only."
  type        = number
  default     = 30
  nullable    = false

  validation {
    condition     = var.state_retention_days >= 1 && var.state_retention_days <= 365 && floor(var.state_retention_days) == var.state_retention_days
    error_message = "state_retention_days must be an integer from 1 through 365."
  }
}

variable "ops_address_space" {
  description = "Explicit IPv4 hub CIDR (default /24). The installer must reject overlap with app, VPN, peer, and resolver ranges before approval."
  type        = string
  default     = "10.70.0.0/24"
  nullable    = false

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

variable "runner_subnet_prefix" {
  description = "Optional runner-subnet IPv4 CIDR inside ops_address_space. Null derives the first quarter (e.g. /26 from /24)."
  type        = string
  default     = null

  validation {
    condition     = var.runner_subnet_prefix == null || can(cidrnetmask(var.runner_subnet_prefix))
    error_message = "runner_subnet_prefix must be null or an IPv4 CIDR."
  }
}

variable "pe_subnet_prefix" {
  description = "Optional private-endpoint-subnet IPv4 CIDR inside ops_address_space. Null derives the second quarter (e.g. /26 from /24)."
  type        = string
  default     = null

  validation {
    condition     = var.pe_subnet_prefix == null || can(cidrnetmask(var.pe_subnet_prefix))
    error_message = "pe_subnet_prefix must be null or an IPv4 CIDR."
  }
}

variable "enable_bastion" {
  description = "Explicitly add Standard Bastion native tunneling for the private runner. It is never inferred from tool availability."
  type        = bool
  default     = false
  nullable    = false
}

variable "bastion_subnet_prefix" {
  description = "Dedicated /26 AzureBastionSubnet prefix inside the reviewed ops CIDR."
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

variable "enable_public_egress" {
  description = "Explicitly opt into bootstrap's outbound-only NAT path. False creates no public IP or replacement route; the deployment must provide an approved private management, identity, and artifact path."
  type        = bool
  default     = false
  nullable    = false
}

variable "runner_ssh_public_key" {
  description = "Public SSH key for the private runner. Never provide a private key, password, or registration token."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^ssh-(ed25519|rsa) [A-Za-z0-9+/]+={0,2}( [^\\r\\n]+)?$", trimspace(var.runner_ssh_public_key)))
    error_message = "runner_ssh_public_key must be a single OpenSSH RSA or Ed25519 public key."
  }
}

variable "runner_admin_username" {
  description = "Lowercase Linux username used only for key-authenticated private runner access."
  type        = string
  default     = "fdairunner"
  nullable    = false

  validation {
    condition     = can(regex("^[a-z_][a-z0-9_-]{0,30}$", var.runner_admin_username))
    error_message = "runner_admin_username must be a valid lowercase Linux username of at most 31 characters."
  }
}

variable "runner_parallelism" {
  description = "Number of isolated GitHub Actions runner slots to enroll after Foundation verification."
  type        = number
  default     = 1
  nullable    = false

  validation {
    condition     = var.runner_parallelism >= 1 && var.runner_parallelism <= 5 && floor(var.runner_parallelism) == var.runner_parallelism
    error_message = "runner_parallelism must be an integer from 1 through 5."
  }
}

variable "runner_source_image_id" {
  description = "Exact prebuilt managed-image or numeric gallery image-version ARM ID for offline bootstrap. Leave empty in online Marketplace mode."
  type        = string
  default     = ""
  nullable    = false

  validation {
    condition     = var.runner_bootstrap_mode == "offline" ? var.runner_source_image_id != "" : var.runner_source_image_id == ""
    error_message = "runner_source_image_id is required in offline mode and must be empty in online mode."
  }
}

variable "runner_bootstrap_mode" {
  description = "Managed-host bootstrap source. Online uses an exact Marketplace Ubuntu version and checksum-pinned bootstrap; offline uses a prebuilt image."
  type        = string
  default     = "offline"
  nullable    = false

  validation {
    condition     = contains(["online", "offline"], var.runner_bootstrap_mode)
    error_message = "runner_bootstrap_mode must be online or offline."
  }
}

variable "runner_marketplace_image_version" {
  description = "Exact Canonical Ubuntu 24.04 server image version used in online bootstrap. Leave empty in offline mode."
  type        = string
  default     = ""
  nullable    = false

  validation {
    condition = (
      var.runner_bootstrap_mode == "online"
      ? can(regex("^([0-9]+\\.)+[0-9]+$", var.runner_marketplace_image_version))
      : var.runner_marketplace_image_version == ""
    )
    error_message = "runner_marketplace_image_version must be exact in online mode and empty in offline mode."
  }
}

variable "runner_image_toolchain_digest" {
  description = "SHA-256 provenance binding read back from the exact runner image before Foundation planning. It grants no apply or readiness authority."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[0-9a-f]{64}$", var.runner_image_toolchain_digest))
    error_message = "runner_image_toolchain_digest must be a lowercase SHA-256 digest."
  }
}

variable "runner_image_source_commit" {
  description = "Original source revision recorded on the verified runner image. Empty uses the current Foundation source for same-source deployments."
  type        = string
  default     = ""
  nullable    = false

  validation {
    condition     = var.runner_image_source_commit == "" || can(regex("^[0-9a-f]{40}$", var.runner_image_source_commit))
    error_message = "runner_image_source_commit must be empty or a lowercase 40-character commit."
  }
}

variable "runner_image_verified_source_commit" {
  description = "Signed verifier revision that produced the accepted runner-image receipt. Empty uses the original image source for same-source deployments."
  type        = string
  default     = ""
  nullable    = false

  validation {
    condition     = var.runner_image_verified_source_commit == "" || can(regex("^[0-9a-f]{40}$", var.runner_image_verified_source_commit))
    error_message = "runner_image_verified_source_commit must be empty or a lowercase 40-character commit."
  }
}

variable "runner_image_run_digest" {
  description = "Original runner-image run digest for a separately verified image receipt. Empty preserves same-run compatibility."
  type        = string
  default     = ""
  nullable    = false

  validation {
    condition     = var.runner_image_run_digest == "" || can(regex("^[0-9a-f]{64}$", var.runner_image_run_digest))
    error_message = "runner_image_run_digest must be empty or a lowercase SHA-256 digest."
  }
}

variable "runner_image_receipt_digest" {
  description = "Exact verification receipt digest for a runner image produced by another signed run. Empty preserves same-run compatibility."
  type        = string
  default     = ""
  nullable    = false

  validation {
    condition     = var.runner_image_receipt_digest == "" || can(regex("^[0-9a-f]{64}$", var.runner_image_receipt_digest))
    error_message = "runner_image_receipt_digest must be empty or a lowercase SHA-256 digest."
  }
}

variable "runner_vm_size" {
  description = "Reviewed runner size with quota and enough local ResourceDisk capacity for the pinned image."
  type        = string
  default     = "Standard_D8ds_v5"
  nullable    = false
}

variable "runner_encryption_at_host_enabled" {
  description = "Encrypt the runner's ephemeral OS disk and caches at the host. Register the Microsoft.Compute/EncryptionAtHost feature on the subscription first; without it Azure refuses the VM."
  type        = bool
  default     = false
  nullable    = false
}

variable "source_commit" {
  description = "Exact verified source revision recorded on foundation resources; a reference, not an approval."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[0-9a-f]{40}$", var.source_commit))
    error_message = "source_commit must be a lowercase 40-character Git SHA."
  }
}

variable "run_digest" {
  description = "SHA-256 digest binding the provisioning run, recorded as provenance on every taggable foundation resource. It grants no authority."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[0-9a-f]{64}$", var.run_digest))
    error_message = "run_digest must be a lowercase SHA-256 digest."
  }
}

variable "foundation_context_digest" {
  description = "Explicit SHA-256 foundation context binding for the foundation-owned app resource group. Pass this unchanged to the platform's reference-only mode; it is not an approval or readiness claim."
  type        = string
  nullable    = false

  validation {
    condition     = can(regex("^[0-9a-f]{64}$", var.foundation_context_digest))
    error_message = "foundation_context_digest must be a lowercase SHA-256 digest."
  }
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

variable "ops_vnet_name" {
  description = "Optional ops (hub) VNet name. Null keeps the generated name."
  type        = string
  default     = null

  validation {
    condition     = var.ops_vnet_name == null || can(regex("^[A-Za-z0-9]([A-Za-z0-9._-]{0,62}[A-Za-z0-9])?$", var.ops_vnet_name))
    error_message = "ops_vnet_name must be null or 1-64 characters starting/ending with alphanumeric ([A-Za-z0-9._-])."
  }
}
