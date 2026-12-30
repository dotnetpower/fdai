# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "name" {
  description = "VNet name, e.g. vnet-fdai-dev-krc."
  type        = string
}

variable "location" {
  type = string
}

variable "resource_group_name" {
  type = string
}

variable "address_space" {
  description = "VNet CIDR. A /24 uses a compact layout (workload-profile Container Apps environment); /22 or larger uses the roomy layout. Subnets are derived from it unless set explicitly."
  type        = string
  default     = "10.60.0.0/24"

  validation {
    condition = (
      can(cidrsubnet(var.address_space, 0, 0)) &&
      try(cidrsubnet(var.address_space, 0, 0) == var.address_space, false) &&
      can(regex("^(10\\.|172\\.(1[6-9]|2[0-9]|3[01])\\.|192\\.168\\.)", var.address_space)) &&
      try(tonumber(split("/", var.address_space)[1]) >= 16 && tonumber(split("/", var.address_space)[1]) <= 24, false)
    )
    error_message = "address_space must be a canonical RFC1918 private IPv4 CIDR between /16 and /24."
  }
}

variable "functions_address_space" {
  description = "Additional VNet CIDR reserved for development Function Apps."
  type        = string
  default     = "10.60.4.0/24"
}

variable "enable_functions_subnet" {
  description = "Whether to add the Flex Consumption address space and delegated subnet."
  type        = bool
  default     = false
}

variable "enable_evidence_target_subnet" {
  description = "Whether to add the isolated subnet for the development OHL scale-out evidence target."
  type        = bool
  default     = false
}

variable "enable_aks_subnet" {
  description = "Whether to add the secondary address space and subnet owned by an AKS runtime."
  type        = bool
  default     = false
}

variable "aks_address_space" {
  description = "Optional secondary VNet CIDR reserved for AKS nodes. Null keeps AKS subnets inside address_space (fits in a single /24 with Azure CNI Overlay)."
  type        = string
  default     = null
}

variable "aks_subnet_prefix" {
  description = "AKS node subnet CIDR. Null derives automatically from aks_address_space or address_space."
  type        = string
  default     = null
}

variable "aks_api_server_subnet_prefix" {
  description = "AKS API Server VNet Integration subnet CIDR (>= /28). Null derives automatically from aks_address_space or address_space."
  type        = string
  default     = null
}

variable "pe_subnet_prefix" {
  description = "Private-endpoint subnet CIDR (must fit inside address_space)."
  type        = string
  default     = null
}

variable "infra_subnet_prefix" {
  description = "Container App Environment infrastructure subnet CIDR. MUST be >= /23 for a Consumption environment."
  type        = string
  default     = null
}

variable "postgres_subnet_prefix" {
  description = "PostgreSQL Flexible Server delegated subnet CIDR (must fit inside address_space)."
  type        = string
  default     = null
}

variable "functions_subnet_prefix" {
  description = "Flex Consumption VNet integration subnet CIDR. A single app requires at least /27."
  type        = string
  default     = "10.60.4.0/27"
}

variable "evidence_target_subnet_prefix" {
  description = "OHL scale-out evidence target subnet CIDR inside functions_address_space."
  type        = string
  default     = "10.60.4.32/27"
}

variable "pe_subnet_name" {
  description = "Optional Private Endpoint subnet name. Null keeps 'snet-pe'."
  type        = string
  default     = null
}

variable "infra_subnet_name" {
  description = "Optional Container App Environment infra subnet name. Null keeps 'snet-infra'."
  type        = string
  default     = null
}

variable "postgres_subnet_name" {
  description = "Optional PostgreSQL delegated subnet name. Null keeps 'snet-postgres'."
  type        = string
  default     = null
}

variable "aks_subnet_name" {
  description = "Optional AKS node subnet name. Null keeps 'snet-aks'."
  type        = string
  default     = null
}

variable "aks_api_server_subnet_name" {
  description = "Optional AKS API server integration subnet name. Null keeps 'snet-aks-api'."
  type        = string
  default     = null
}

variable "tags" {
  type    = map(string)
  default = {}
}
