# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "subscription_id" {
  type        = string
  description = "Explicitly approved Azure subscription. Supply outside source control."
}

variable "resource_group_name" {
  type        = string
  description = "Existing resource group created by infra/ci-runner."
}

variable "location" {
  type = string
}

variable "name" {
  type        = string
  description = "Resource name stem used by infra/ci-runner."
}

variable "subnet_prefix" {
  type        = string
  default     = "10.240.1.0/27"
  description = "Unused /27 or larger inside the CI VNet address space."
}

variable "github_repository" {
  type        = string
  description = "Public repository in owner/name form. Job status is read without a credential."

  validation {
    condition     = can(regex("^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$", var.github_repository))
    error_message = "Use owner/name."
  }
}

variable "runner_label" {
  type    = string
  default = "fdai-ci-docker"
}

variable "workflow_paths" {
  type = list(string)
  default = [
    ".github/workflows/ci.yml",
    ".github/workflows/container-supply-chain.yml",
    ".github/workflows/lifecycle-hub-deploy.yml",
    ".github/workflows/release-hub-publish.yml",
  ]
  description = "Workflows that contain jobs for the Docker runner label."
}

variable "image" {
  type        = string
  default     = "mcr.microsoft.com/azure-cli:2.94.1@sha256:32a819682322c5479caff119b47bf5d74ee2c745f779220b719046560c37903a"
  description = "Digest-pinned image with bash, curl, jq, and the Azure CLI."

  validation {
    condition     = can(regex("@sha256:[a-f0-9]{64}$", var.image))
    error_message = "Pin the image by digest."
  }
}

variable "additional_tags" {
  type    = map(string)
  default = {}
}
