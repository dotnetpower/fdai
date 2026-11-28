# Microsoft Defender for Cloud (CNAPP) subscription-wide threat protection plans.

variable "plans" {
  description = "Defender for Cloud Standard plans to enforce across the subscription."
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

resource "azurerm_security_center_subscription_pricing" "plans" {
  for_each      = var.plans
  tier          = "Standard"
  resource_type = each.value
}
