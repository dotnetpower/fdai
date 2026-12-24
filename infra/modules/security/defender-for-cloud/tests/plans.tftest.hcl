# Offline mock plans for Defender for Cloud plan cost-review toggles.
# Run: terraform -chdir=infra/modules/security/defender-for-cloud test

mock_provider "azurerm" {}

run "appservices_and_ai_off_by_default" {
  command = plan

  assert {
    condition     = !contains(keys(azurerm_security_center_subscription_pricing.plans), "AppServices") && !contains(keys(azurerm_security_center_subscription_pricing.plans), "AI")
    error_message = "AppServices and AI plans must stay off until explicit cost-review opt-in."
  }

  assert {
    condition     = alltrue([for p in ["Arm", "StorageAccounts", "KeyVaults"] : contains(keys(azurerm_security_center_subscription_pricing.plans), p)])
    error_message = "Mandatory baseline plans Arm, StorageAccounts, and KeyVaults must be enabled."
  }

  assert {
    condition     = toset(output.pending_cost_review_mandatory_plans) == toset(["AppServices", "AI"])
    error_message = "Pending cost-review output must list AppServices and AI."
  }
}

run "appservices_and_ai_opt_in" {
  command = plan

  variables {
    enable_defender_appservices_plan = true
    enable_defender_ai_plan          = true
  }

  assert {
    condition     = azurerm_security_center_subscription_pricing.plans["AppServices"].tier == "Standard" && azurerm_security_center_subscription_pricing.plans["AI"].tier == "Standard"
    error_message = "AppServices and AI Standard plans must be enabled when toggled on."
  }

  assert {
    condition     = length(output.pending_cost_review_mandatory_plans) == 0
    error_message = "No mandatory plans remain pending once both toggles are enabled."
  }
}
