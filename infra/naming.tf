# -----------------------------------------------------------------------
# Optional generic enterprise naming convention and per-resource name
# overrides. Null/empty preserves the canonical Microsoft CAF names with
# zero state drift for existing deployments.
#
# Pattern:
#   [prefix]-[org_code]-[system_code]-[type_code]-[role]-[workload_code]-[mgmt_code]-[zone_code]-[postfix]
# (empty segments omitted; hyphens stripped automatically for ACR).
# -----------------------------------------------------------------------

variable "naming_convention" {
  description = "Optional customer-agnostic enterprise naming convention. Null keeps default Microsoft CAF resource names."
  type = object({
    org_code      = optional(string, "")
    system_code   = optional(string, "fdai")
    workload_code = optional(string, "")
    mgmt_code     = optional(string, "")
    zone_code     = optional(string, "")
    prefix        = optional(string, "")
    postfix       = optional(string, "")
    type_codes    = optional(map(string), {})
  })
  default = null
}

variable "resource_name_overrides" {
  description = "Optional per-resource exact name overrides (keys: resource_group, vnet, subnet_pe, subnet_infra, subnet_postgres, subnet_aks, subnet_aks_api, acr, key_vault, event_bus, event_bus_ops, postgres, log_analytics)."
  type        = map(string)
  default     = {}
}

locals {
  naming_enabled = var.naming_convention != null
  nc_prefix      = var.naming_convention != null && var.naming_convention.prefix != null ? lower(trimspace(var.naming_convention.prefix)) : ""
  nc_org         = var.naming_convention != null && var.naming_convention.org_code != null ? lower(trimspace(var.naming_convention.org_code)) : ""
  nc_sys_raw     = var.naming_convention != null && var.naming_convention.system_code != null ? lower(trimspace(var.naming_convention.system_code)) : ""
  nc_sys         = local.nc_sys_raw != "" ? local.nc_sys_raw : var.workload
  nc_workload    = var.naming_convention != null && var.naming_convention.workload_code != null ? lower(trimspace(var.naming_convention.workload_code)) : ""
  nc_mgmt        = var.naming_convention != null && var.naming_convention.mgmt_code != null ? lower(trimspace(var.naming_convention.mgmt_code)) : ""
  nc_zone        = var.naming_convention != null && var.naming_convention.zone_code != null ? lower(trimspace(var.naming_convention.zone_code)) : ""
  nc_postfix     = var.naming_convention != null && var.naming_convention.postfix != null ? lower(trimspace(var.naming_convention.postfix)) : ""
  nc_sbn_zone    = local.nc_zone != "" ? local.nc_zone : "pri"

  nc_tc = merge({
    rg       = "rg"
    vnet     = "vnet"
    subnet   = "sbn"
    acr      = "acr"
    kv       = "kv"
    eh       = "eh"
    postgres = "pgdb"
    log      = "log"
    cdn      = "cdn"
  }, var.naming_convention != null && var.naming_convention.type_codes != null ? var.naming_convention.type_codes : {})

  nc_base_head = compact([local.nc_prefix, local.nc_org, local.nc_sys])
  nc_base_tail = compact([local.nc_workload, local.nc_mgmt, local.nc_zone, local.nc_postfix])
  nc_sbn_tail  = compact([local.nc_workload, local.nc_mgmt, local.nc_sbn_zone, local.nc_postfix])

  nc_rg           = join("-", concat(local.nc_base_head, [local.nc_tc["rg"]], local.nc_base_tail))
  nc_vnet         = join("-", concat(local.nc_base_head, [local.nc_tc["vnet"]], local.nc_base_tail))
  nc_sbn_pe       = join("-", concat(local.nc_base_head, [local.nc_tc["subnet"], "pe"], local.nc_sbn_tail))
  nc_sbn_infra    = join("-", concat(local.nc_base_head, [local.nc_tc["subnet"], "app"], local.nc_sbn_tail))
  nc_sbn_postgres = join("-", concat(local.nc_base_head, [local.nc_tc["subnet"], "db"], local.nc_sbn_tail))
  nc_sbn_aks      = join("-", concat(local.nc_base_head, [local.nc_tc["subnet"], "aks"], local.nc_sbn_tail))
  nc_sbn_aks_api  = join("-", concat(local.nc_base_head, [local.nc_tc["subnet"], "aksapi"], local.nc_sbn_tail))
  nc_acr = substr(
    replace(
      lower(join("", concat(
        local.nc_base_head,
        compact([local.nc_workload, local.nc_tc["acr"], local.nc_mgmt, local.nc_postfix]),
      ))),
      "-",
      "",
    ),
    0,
    50,
  )
  nc_kv       = substr(join("-", concat(local.nc_base_head, [local.nc_tc["kv"]], local.nc_base_tail)), 0, 24)
  nc_eh       = substr(join("-", concat(local.nc_base_head, [local.nc_tc["eh"]], local.nc_base_tail)), 0, 50)
  nc_eh_ops   = substr(join("-", concat(local.nc_base_head, [local.nc_tc["eh"], "ops"], local.nc_base_tail)), 0, 50)
  nc_postgres = substr(join("-", concat(local.nc_base_head, [local.nc_tc["postgres"]], local.nc_base_tail)), 0, 63)
  nc_log      = substr(join("-", concat(local.nc_base_head, [local.nc_tc["log"]], local.nc_base_tail)), 0, 63)

  resolved_resource_group_name = lookup(
    var.resource_name_overrides,
    "resource_group",
    local.naming_enabled ? local.nc_rg : "rg-${var.workload}${local.full_suffix}",
  )
  resolved_vnet_name = (
    var.app_vnet_name != null ? var.app_vnet_name : lookup(
      var.resource_name_overrides,
      "vnet",
      local.naming_enabled ? local.nc_vnet : "vnet-${var.workload}${local.full_suffix}",
    )
  )
  resolved_subnet_pe_name       = lookup(var.resource_name_overrides, "subnet_pe", local.naming_enabled ? local.nc_sbn_pe : null)
  resolved_subnet_infra_name    = lookup(var.resource_name_overrides, "subnet_infra", local.naming_enabled ? local.nc_sbn_infra : null)
  resolved_subnet_postgres_name = lookup(var.resource_name_overrides, "subnet_postgres", local.naming_enabled ? local.nc_sbn_postgres : null)
  resolved_subnet_aks_name      = lookup(var.resource_name_overrides, "subnet_aks", local.naming_enabled ? local.nc_sbn_aks : null)
  resolved_subnet_aks_api_name  = lookup(var.resource_name_overrides, "subnet_aks_api", local.naming_enabled ? local.nc_sbn_aks_api : null)
  resolved_acr_name = lookup(
    var.resource_name_overrides,
    "acr",
    local.naming_enabled ? local.nc_acr : "cr${var.workload}${local.acr_suffix}${var.resource_name_suffix}",
  )
  resolved_key_vault_name = lookup(
    var.resource_name_overrides,
    "key_vault",
    local.naming_enabled ? local.nc_kv : local.key_vault_name,
  )
  resolved_event_bus_name = lookup(
    var.resource_name_overrides,
    "event_bus",
    local.naming_enabled ? local.nc_eh : "evhns-${var.workload}${local.full_suffix}${local.global_name_suffix}",
  )
  resolved_event_bus_ops_name = lookup(
    var.resource_name_overrides,
    "event_bus_ops",
    local.naming_enabled ? local.nc_eh_ops : "evhns-${var.workload}${local.full_suffix}-ops${local.global_name_suffix}",
  )
  resolved_postgres_name = lookup(
    var.resource_name_overrides,
    "postgres",
    local.naming_enabled ? local.nc_postgres : "psql-${var.workload}${local.full_suffix}${local.global_name_suffix}",
  )
  resolved_log_analytics_name = lookup(
    var.resource_name_overrides,
    "log_analytics",
    local.naming_enabled ? local.nc_log : "log-${var.workload}${local.full_suffix}",
  )
}

output "planned_resource_names" {
  description = "Pre-creation manifest of resolved Azure resource names (visible during terraform plan before apply)."
  value = {
    resource_group  = local.resolved_resource_group_name
    vnet            = local.resolved_vnet_name
    subnet_pe       = local.resolved_subnet_pe_name != null ? local.resolved_subnet_pe_name : "snet-pe"
    subnet_infra    = local.resolved_subnet_infra_name != null ? local.resolved_subnet_infra_name : "snet-infra"
    subnet_postgres = local.resolved_subnet_postgres_name != null ? local.resolved_subnet_postgres_name : "snet-postgres"
    subnet_aks      = local.resolved_subnet_aks_name != null ? local.resolved_subnet_aks_name : "snet-aks"
    subnet_aks_api  = local.resolved_subnet_aks_api_name != null ? local.resolved_subnet_aks_api_name : "snet-aks-api"
    acr             = local.resolved_acr_name
    key_vault       = local.resolved_key_vault_name
    event_bus       = local.resolved_event_bus_name
    event_bus_ops   = local.resolved_event_bus_ops_name
    postgres        = local.resolved_postgres_name
    log_analytics   = local.resolved_log_analytics_name
  }
}
