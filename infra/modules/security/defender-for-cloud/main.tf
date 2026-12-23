# Microsoft Defender for Cloud (CNAPP) subscription-wide threat protection plans.
# Mandatory 5 core plans (Section 3 #11): AppServices, Arm, StorageAccounts, KeyVaults, AI.
# AppServices and AI carry per-instance / usage-based pricing and are opt-in via explicit
# cost-review toggles (`enable_defender_appservices_plan`, `enable_defender_ai_plan`).

variable "plans" {
  description = "Base Defender for Cloud Standard plans to enforce across the subscription."
  type        = set(string)
  default = [
    "Arm",
    "CloudPosture",
    "Containers",
    "Dns",
    "KeyVaults",
    "OpenSourceRelationalDatabases",
    "StorageAccounts",
    "VirtualMachines",
  ]
}

variable "enable_defender_appservices_plan" {
  description = "Enable Defender for App Service (AppServices Standard plan). Verify instance-based monthly cost before enabling."
  type        = bool
  default     = false
}

variable "enable_defender_ai_plan" {
  description = "Enable Defender for AI Services (AI Standard plan). Verify AI consumption/token pricing before enabling."
  type        = bool
  default     = false
}

locals {
  effective_plans = toset(concat(
    tolist(var.plans),
    var.enable_defender_appservices_plan ? ["AppServices"] : [],
    var.enable_defender_ai_plan ? ["AI"] : [],
  ))
}

resource "azurerm_security_center_subscription_pricing" "plans" {
  for_each      = local.effective_plans
  tier          = "Standard"
  resource_type = each.value
}

output "enabled_standard_plans" {
  description = "Defender for Cloud Standard plans enabled on this subscription."
  value       = sort(tolist(local.effective_plans))
}

output "pending_cost_review_mandatory_plans" {
  description = "Mandatory Section 3 #11 Defender plans awaiting explicit cost review opt-in."
  value = compact([
    var.enable_defender_appservices_plan ? "" : "AppServices",
    var.enable_defender_ai_plan ? "" : "AI",
  ])
}
