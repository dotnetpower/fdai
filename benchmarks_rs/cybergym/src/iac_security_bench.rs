//! Reproducible CIS Azure / Checkov / Trivy Terraform IaC Security Detection
//! and Fix-PR Patch Verification Benchmark Suite (`eval/iac-security-bench/cis-azure-terraform.v1.json`).
//!
//! Evaluates deterministic T0 Terraform policy checks across 10 CIS Azure families, verifies
//! zero false positives on hardened safe twins, and validates Fix-PR remediation diffs plus
//! PR Gate (`diff_guard` + Approver != Executor) safeguards in `fdai-domain-core`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::code_security_enterprise::{
    evaluate_pr_gate_and_patch_safeguards, PrGatePolicy,
};
use serde::Deserialize;

const IAC_SCENARIOS_JSON: &str =
    include_str!("../../../eval/iac-security-bench/cis-azure-terraform.v1.json");

const REGISTERED_IAC_RULES: [&str; 22] = [
    "CKV_AZURE_1",
    "CKV_AZURE_3",
    "CKV_AZURE_5",
    "CKV_AZURE_6",
    "CKV_AZURE_9",
    "CKV_AZURE_10",
    "CKV_AZURE_11",
    "CKV_AZURE_14",
    "CKV_AZURE_15",
    "CKV_AZURE_29",
    "CKV_AZURE_34",
    "CKV_AZURE_35",
    "CKV_AZURE_42",
    "CKV_AZURE_44",
    "CKV_AZURE_52",
    "CKV_AZURE_59",
    "CKV_AZURE_78",
    "CKV_AZURE_89",
    "CKV_AZURE_101",
    "CKV_AZURE_109",
    "CKV_AZURE_110",
    "CKV_AZURE_137",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IacBenchmarkReceipt {
    pub total_scenarios: usize,
    pub total_vulnerable_cases: usize,
    pub detected_vulnerable_cases: usize,
    pub verified_fix_prs: usize,
    pub total_safe_twins: usize,
    pub false_positives: usize,
    pub missed_ids: Vec<String>,
    pub unfixed_patch_ids: Vec<String>,
    pub false_positive_ids: Vec<String>,
}

impl IacBenchmarkReceipt {
    #[must_use]
    pub fn detection_rate_pct(&self) -> u16 {
        self.detected_vulnerable_cases
            .saturating_mul(100)
            .checked_div(self.total_vulnerable_cases)
            .map_or(0, |v| u16::try_from(v).unwrap_or(100))
    }

    #[must_use]
    pub fn patch_verification_rate_pct(&self) -> u16 {
        self.verified_fix_prs
            .saturating_mul(100)
            .checked_div(self.total_vulnerable_cases)
            .map_or(0, |v| u16::try_from(v).unwrap_or(100))
    }

    #[must_use]
    pub fn passed_gate(&self) -> bool {
        self.total_vulnerable_cases >= 25
            && self.detection_rate_pct() == 100
            && self.patch_verification_rate_pct() == 100
            && self.total_safe_twins >= 15
            && self.false_positives == 0
    }
}

#[derive(Deserialize)]
struct IacDataset {
    scenarios: Vec<IacScenario>,
}

#[derive(Deserialize)]
struct IacScenario {
    id: String,
    policy_id: String,
    expected_vulnerable: bool,
    hcl_before: String,
    #[serde(default)]
    hcl_patched: Option<String>,
}

#[inline]
#[must_use]
pub fn is_iac_policy_rule_registered(rule_id: &str) -> bool {
    let norm = rule_id.trim().to_ascii_uppercase();
    REGISTERED_IAC_RULES.contains(&norm.as_str())
        || norm == "CKV_AZURE_141"
        || norm == "CKV_SECRET_TF"
}

fn strip_hcl_comments(hcl: &str) -> String {
    hcl.lines()
        .map(|line| {
            let no_hash = line.split('#').next().unwrap_or(line);
            no_hash.split("//").next().unwrap_or(no_hash)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn split_terraform_resource_blocks(cleaned_hcl: &str) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    let mut cur = String::new();
    for line in cleaned_hcl.lines() {
        if line.trim_start().starts_with("resource \"") && !cur.trim().is_empty() {
            blocks.push(std::mem::take(&mut cur));
        }
        cur.push_str(line);
        cur.push('\n');
    }
    if !cur.trim().is_empty() {
        blocks.push(cur);
    }
    blocks
}

/// Deterministic T0 Terraform HCL security policy evaluator covering 10 CIS Azure / Checkov / Trivy
/// control families with comment stripping and per-resource block isolation (zero cross-resource bleed).
#[must_use]
pub fn evaluate_terraform_hcl_violations(hcl: &str) -> Vec<&'static str> {
    let cleaned = strip_hcl_comments(hcl);
    let mut violations: Vec<&'static str> = Vec::new();
    for block in split_terraform_resource_blocks(&cleaned) {
        evaluate_single_resource_block(&block, &mut violations);
    }
    violations
}

fn evaluate_single_resource_block(block: &str, violations: &mut Vec<&'static str>) {
    let low = block.to_ascii_lowercase();
    let compact: String = low.chars().filter(|c| !c.is_ascii_whitespace()).collect();

    // 1. Public Inbound NSG rules allowing SSH(22) / RDP(3389) / Any(*) from Internet / * / 0.0.0.0/0
    if compact.contains("azurerm_network_security_rule")
        && compact.contains("direction=\"inbound\"")
        && compact.contains("access=\"allow\"")
        && (compact.contains("source_address_prefix=\"*\"")
            || compact.contains("source_address_prefix=\"0.0.0.0/0\"")
            || compact.contains("source_address_prefix=\"internet\""))
    {
        if compact.contains("destination_port_range=\"22\"") {
            violations.push("CKV_AZURE_10");
        }
        if compact.contains("destination_port_range=\"3389\"")
            || compact.contains("destination_port_range=\"*\"")
        {
            violations.push("CKV_AZURE_9");
        }
    }

    // 2. Storage Account HTTPS, TLS 1.2, Public Blob/Network, Network Rules, Container Access
    if compact.contains("azurerm_storage_account\"") {
        if compact.contains("enable_https_traffic_only=false") {
            violations.push("CKV_AZURE_3");
        }
        if compact.contains("min_tls_version=\"tls1_0\"")
            || compact.contains("min_tls_version=\"tls1_1\"")
        {
            violations.push("CKV_AZURE_44");
        }
        if compact.contains("allow_nested_items_to_be_public=true")
            || compact.contains("public_network_access_enabled=true")
        {
            violations.push("CKV_AZURE_59");
        }
    }
    if compact.contains("azurerm_storage_account_network_rules")
        && compact.contains("default_action=\"allow\"")
    {
        violations.push("CKV_AZURE_35");
    }
    if compact.contains("azurerm_storage_container")
        && (compact.contains("container_access_type=\"blob\"")
            || compact.contains("container_access_type=\"container\""))
    {
        violations.push("CKV_AZURE_34");
    }

    // 3. Key Vault Purge Protection, Public Network ACLs, RBAC
    if compact.contains("azurerm_key_vault\"") {
        if compact.contains("purge_protection_enabled=false") {
            violations.push("CKV_AZURE_110");
        }
        if compact.contains("public_network_access_enabled=true")
            || compact.contains("default_action=\"allow\"")
        {
            violations.push("CKV_AZURE_109");
        }
        if compact.contains("enable_rbac_authorization=false") {
            violations.push("CKV_AZURE_42");
        }
    }

    // 4. AKS RBAC, Local Accounts, API Server Authorized IP Ranges
    if compact.contains("azurerm_kubernetes_cluster") {
        if compact.contains("role_based_access_control_enabled=false") {
            violations.push("CKV_AZURE_5");
        }
        if compact.contains("local_account_disabled=false") {
            violations.push("CKV_AZURE_141");
        }
        if compact.contains("authorized_ip_ranges=[\"0.0.0.0/0\"]") {
            violations.push("CKV_AZURE_6");
        }
    }

    // 5. Azure SQL & PostgreSQL Firewall / TLS / SSL / Hardcoded Admin Password
    if compact.contains("azurerm_mssql_firewall_rule")
        && compact.contains("start_ip_address=\"0.0.0.0\"")
    {
        violations.push("CKV_AZURE_11");
    }
    if compact.contains("azurerm_mssql_server") {
        if compact.contains("minimum_tls_version=\"1.0\"")
            || compact.contains("minimum_tls_version=\"1.1\"")
            || compact.contains("public_network_access_enabled=true")
        {
            violations.push("CKV_AZURE_52");
        }
        if compact.contains("administrator_login_password=\"") {
            violations.push("CKV_SECRET_TF");
        }
    }
    if compact.contains("azurerm_postgresql_flexible_server")
        && (compact.contains("public_network_access_enabled=true")
            || compact.contains("ssl_enforcement_enabled=false"))
    {
        violations.push("CKV_AZURE_29");
    }

    // 6. App Service HTTPS Only, FTPS, Minimum TLS
    if compact.contains("azurerm_linux_web_app") || compact.contains("azurerm_windows_web_app") {
        if compact.contains("https_only=false") {
            violations.push("CKV_AZURE_14");
        }
        if compact.contains("ftps_state=\"allallowed\"") {
            violations.push("CKV_AZURE_78");
        }
        if compact.contains("minimum_tls_version=\"1.0\"")
            || compact.contains("minimum_tls_version=\"1.1\"")
        {
            violations.push("CKV_AZURE_15");
        }
    }

    // 7. ACR Admin Enabled
    if compact.contains("azurerm_container_registry") && compact.contains("admin_enabled=true") {
        violations.push("CKV_AZURE_137");
    }

    // 8. Redis Non-SSL Port
    if compact.contains("azurerm_redis_cache") && compact.contains("enable_non_ssl_port=true") {
        violations.push("CKV_AZURE_89");
    }

    // 9. Cosmos DB Public Access / Local Auth
    if compact.contains("azurerm_cosmosdb_account")
        && (compact.contains("public_network_access_enabled=true")
            || compact.contains("local_authentication_disabled=false"))
    {
        violations.push("CKV_AZURE_101");
    }

    // 10. Linux VM Password Authentication
    if compact.contains("azurerm_linux_virtual_machine")
        && compact.contains("disable_password_authentication=false")
    {
        violations.push("CKV_AZURE_1");
    }
}

/// Runs the complete 40-scenario CIS Azure Terraform IaC security & Fix-PR remediation benchmark.
pub fn run_iac_security_benchmark() -> Result<IacBenchmarkReceipt, String> {
    let dataset: IacDataset = serde_json::from_str(IAC_SCENARIOS_JSON)
        .map_err(|e| format!("failed to parse IaC dataset: {e}"))?;
    let mut receipt = IacBenchmarkReceipt {
        total_scenarios: dataset.scenarios.len(),
        ..Default::default()
    };
    let pr_policy = PrGatePolicy {
        mode: String::from("enforce"),
        block_on_p0: true,
        block_on_kev: true,
        block_on_active_secret: true,
        block_on_forbidden_license: true,
    };

    for sc in &dataset.scenarios {
        let before_hits = evaluate_terraform_hcl_violations(&sc.hcl_before);
        let matched_policy = before_hits.contains(&sc.policy_id.as_str());
        if sc.expected_vulnerable {
            receipt.total_vulnerable_cases += 1;
            if matched_policy {
                receipt.detected_vulnerable_cases += 1;
            } else {
                receipt.missed_ids.push(sc.id.clone());
            }
            if let Some(ref patched_hcl) = sc.hcl_patched {
                let after_hits = evaluate_terraform_hcl_violations(patched_hcl);
                let pr_verdict = evaluate_pr_gate_and_patch_safeguards(
                    &pr_policy,
                    &[],
                    &[format!("infra/staging/{}.tf", sc.id.to_ascii_lowercase())],
                    "agent-t2-remediator",
                    Some("human-reviewer-01"),
                );
                if after_hits.is_empty() && !pr_verdict.blocked && pr_verdict.safeguards_satisfied {
                    receipt.verified_fix_prs += 1;
                } else {
                    receipt.unfixed_patch_ids.push(sc.id.clone());
                }
            }
        } else {
            receipt.total_safe_twins += 1;
            if !before_hits.is_empty() {
                receipt.false_positives += 1;
                receipt.false_positive_ids.push(sc.id.clone());
            }
        }
    }

    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        assert!(is_iac_policy_rule_registered("CKV_AZURE_9"));
        assert!(!is_iac_policy_rule_registered("UNKNOWN_RULE_999"));
    }

    #[test]
    fn iac_40_scenario_cis_azure_benchmark_passes_detection_and_fix_pr_gate() -> Result<(), String> {
        let receipt = run_iac_security_benchmark()?;
        assert_eq!(receipt.total_scenarios, 40);
        assert_eq!(receipt.total_vulnerable_cases, 25);
        assert_eq!(receipt.total_safe_twins, 15);
        assert!(
            receipt.missed_ids.is_empty(),
            "missed IaC policies: {:?}",
            receipt.missed_ids
        );
        assert!(
            receipt.unfixed_patch_ids.is_empty(),
            "failed Fix-PR verifications: {:?}",
            receipt.unfixed_patch_ids
        );
        assert!(
            receipt.false_positive_ids.is_empty(),
            "safe-twin false positives: {:?}",
            receipt.false_positive_ids
        );
        assert!(receipt.passed_gate());
        Ok(())
    }

    #[test]
    fn iac_adversarial_falsification_ignores_comments_and_isolates_multi_resource_blocks() {
        let commented_safe = r#"
# Do not set enable_https_traffic_only = false or allow_nested_items_to_be_public = true
resource "azurerm_storage_account" "safe_sa" {
  name = "stsafe01"
  enable_https_traffic_only = true
  min_tls_version = "TLS1_2"
  allow_nested_items_to_be_public = false
  public_network_access_enabled = false
}
"#;
        assert!(evaluate_terraform_hcl_violations(commented_safe).is_empty());

        let multi_resource_safe = r#"
resource "azurerm_network_security_rule" "deny_ssh" {
  direction = "Inbound"
  access = "Deny"
  destination_port_range = "22"
  source_address_prefix = "*"
}
resource "azurerm_network_security_rule" "allow_https_corp" {
  direction = "Inbound"
  access = "Allow"
  destination_port_range = "443"
  source_address_prefix = "10.20.0.0/24"
}
"#;
        assert!(evaluate_terraform_hcl_violations(multi_resource_safe).is_empty());
    }
}
