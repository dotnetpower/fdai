# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "subscription_id" { type = string }
variable "tenant_id" { type = string }
variable "location" { type = string }
variable "prefix" { type = string }
variable "resource_group_name" {
  type    = string
  default = null
}
variable "tags" { type = map(string) }
variable "network" {
  type = object({
    vnet     = string
    apps     = string
    database = optional(string)
    secrets  = string
  })
}
variable "database_admin" {
  type    = object({ object_id = string, display_name = string })
  default = null
}
variable "database" {
  type = object({
    sku_name                     = string
    storage_mb                   = number
    backup_retention_days        = number
    geo_redundant_backup_enabled = bool
    zone_redundant               = bool
  })
  default = null
}
variable "log_retention_days" { type = number }
variable "registry" { type = object({ id = string, server = string }) }
variable "image" { type = string }
variable "app_image" {
  type        = string
  default     = null
  description = "Retain the approved serving digest during migration; null uses image."
}
variable "ingress_cidrs" { type = set(string) }
variable "custom_domain" {
  type = object({
    hostname                  = string
    certificate_binding_type  = optional(string)
    certificate_id            = optional(string)
    redirect_default_hostname = optional(bool, false)
    dns_zone = optional(object({
      name                = string
      resource_group_name = string
      ttl                 = optional(number, 300)
    }))
  })
  default = null
}
variable "replicas" { type = object({ min = number, max = number }) }
variable "operator_auth" {
  type = object({
    profile        = string
    tenant_id      = string
    audience       = string
    spa_client_id  = string
    operator_scope = string
    operator_ids   = set(string)
    # People who may read the Hub but not publish, promote, or recall.
    viewer_ids = optional(set(string), [])
    # Object ids of the people who may issue and revoke customer installation serials.
    serial_issuer_ids = optional(set(string), [])
    service_object_id = optional(string)
    service_client_id = optional(string)
    service_role      = optional(string, "Catalog.Read")
    # Serve the signed, content-free catalog export without a bearer token (anonymous consumers).
    public_catalog_export = optional(bool, false)
  })
  default = null
}
variable "timestamp_renewal_check_seconds" {
  type        = number
  default     = 0
  description = "Automatic freshness renewal interval for published content; 0 disables, otherwise 60-3600."
}
variable "enable_apps" {
  type    = bool
  default = false
}
variable "enable_bootstrap_job" {
  type    = bool
  default = false
}
variable "enable_migration_jobs" {
  type    = bool
  default = false
}
variable "secret_versions" {
  type = object({
    database              = optional(string)
    signing_key           = optional(string)
    catalog_snapshot_key  = optional(string)
    catalog_timestamp_key = optional(string)
  })
  default = {}
}
variable "catalog_roles" {
  type = object({
    timestamp_ttl_seconds = optional(number)
    snapshot_ttl_seconds  = optional(number)
  })
  default     = null
  description = "Serve signed TUF snapshot and timestamp metadata; the hub-service module validates every field."
}
