// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise DevSecOps IaC, Terraform, Kubernetes, Docker Compose, Azure AKS/KeyVault & Helm Security Module (`enterprise_devsecops_iac_terraform_helm_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single DevSecOps IaC / Terraform / Helm Security finding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DevSecOpsIacHelmHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
    pub redact_snippet: bool,
}

impl DevSecOpsIacHelmHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        category: &str,
        title: &str,
        severity: &str,
        redact_snippet: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            category: category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            redact_snippet,
        }
    }
}

/// Evaluates an `EdbNode` against 10 Enterprise DevSecOps IaC, Terraform, K8s & Helm rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_devsecops_iac_helm_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<DevSecOpsIacHelmHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
            | NodeKind::IacResource
    ) {
        return hits;
    }
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. Terraform Remote State Encryption Disabled (CWE-312)
    if compact_low.contains("tf_state_encrypt=false")
        || (lower.contains("backend") && compact_low.contains("encrypt=false"))
    {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-tf-state-plaintext-local-backend",
            "CWE-312",
            "IAC-TERRAFORM-STATE",
            "Terraform backend disables state encryption exposing secrets stored in tfstate",
            "error",
            false,
        ));
    }

    // 2. Security Group / NSG Exposing DB/SSH Ports to `0.0.0.0/0` (CWE-284)
    if (lower.contains("0.0.0.0/0") || lower.contains("::/0"))
        && (compact_low.contains("port=5432")
            || compact_low.contains("port=3306")
            || compact_low.contains("port=6379")
            || compact_low.contains("port_range=\"22\""))
    {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-tf-security-group-egress-all-ssh",
            "CWE-284",
            "IAC-NSG-EXPOSURE",
            "Security group/NSG exposes SSH or database port (22/3306/5432/6379) to 0.0.0.0/0",
            "error",
            false,
        ));
    }

    // 3. Kubernetes Seccomp Unconfined / AppArmor Disabled (CWE-250)
    if compact_low.contains("seccompprofile:{type:unconfined}")
        || compact_low.contains("seccomp_profile=\"unconfined\"")
        || compact_low.contains("apparmor:unconfined")
    {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-k8s-seccomp-unconfined-apparmor-off",
            "CWE-250",
            "IAC-K8S-SECCOMP",
            "Kubernetes pod sets seccompProfile/AppArmor to Unconfined; enforce RuntimeDefault",
            "error",
            false,
        ));
    }

    // 4. Kubernetes `shareProcessNamespace: true` / `procMount: Unmasked` (CWE-250)
    if compact_low.contains("shareprocessnamespace:true")
        || compact_low.contains("procmount:unmasked")
    {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-k8s-share-process-namespace-root",
            "CWE-250",
            "IAC-K8S-PROCMOUNT",
            "Kubernetes pod enables shareProcessNamespace or Unmasked procMount allowing container escape",
            "error",
            false,
        ));
    }

    // 5. Kubernetes Namespace Missing Default-Deny NetworkPolicy (CWE-284)
    if compact_low.contains("network_policy_default_deny=false")
        || compact_low.contains("network_policy_default_deny:false")
    {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-k8s-network-policy-missing-default-deny",
            "CWE-284",
            "IAC-K8S-NETPOL",
            "Kubernetes namespace disables default-deny NetworkPolicy allowing unrestricted lateral movement",
            "warning",
            false,
        ));
    }

    // 6. Docker Compose Host PID / Privileged Docker Socket (CWE-250)
    if compact_low.contains("pid:\"host\"")
        || compact_low.contains("pid:host")
        || (lower.contains("docker.sock") && lower.contains("privileged: true"))
    {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-docker-compose-privileged-sock",
            "CWE-250",
            "IAC-DOCKER-COMPOSE",
            "Docker Compose shares host PID namespace or mounts docker.sock with privileged mode",
            "error",
            false,
        ));
    }

    // 7. Azure Key Vault Network ACLs Default Allow All (CWE-284)
    if lower.contains("network_acls")
        && (compact_low.contains("default_action=\"allow\"") || compact_low.contains("default_action='allow'"))
    {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-azure-kv-network-allow-all",
            "CWE-284",
            "IAC-AZURE-KEYVAULT",
            "Azure Key Vault network_acls sets default_action='Allow'; enforce default_action='Deny' with Private Link",
            "error",
            false,
        ));
    }

    // 8. Azure AKS Public API Server Without Authorized IP Ranges (CWE-284)
    if compact_low.contains("private_cluster_enabled=false")
        || compact_low.contains("api_server_authorized_ip_ranges=[\"0.0.0.0/0\"]")
    {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-azure-aks-api-public-no-authorized-ip",
            "CWE-284",
            "IAC-AZURE-AKS",
            "Azure AKS disables private cluster or exposes Kubernetes API server to 0.0.0.0/0",
            "error",
            false,
        ));
    }

    // 9. GitHub Actions `workflow_run` Downloading & Executing Untrusted PR Artifact (CWE-494)
    if lower.contains("workflow_run") && lower.contains("download-artifact") && !lower.contains("verify_digest") {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-github-actions-artifact-poison",
            "CWE-494",
            "IAC-GHA-ARTIFACT",
            "Privileged workflow_run downloads untrusted PR artifact without digest/provenance verification",
            "error",
            false,
        ));
    }

    // 10. Helm Plaintext Secret in `values.yaml` (Strictly Redacted!, CWE-798)
    let has_helm_secret = (compact_low.contains("helm_values_tlskey=\"")
        || compact_low.contains("helm_secret_password=\"")
        || (lower.contains("helm") && compact_low.contains("apikey:\"")))
        && !lower.contains("externalsecret")
        && !lower.contains("example")
        && !lower.contains("redacted");
    if has_helm_secret && raw_snip.len() >= 20 {
        hits.push(DevSecOpsIacHelmHit::new(
            "fdai-ql/iac-helm-secret-plaintext-values",
            "CWE-798",
            "IAC-HELM-SECRET",
            "Plaintext secret embedded in Helm values configuration (redacted); use ExternalSecrets/SealedSecrets",
            "error",
            true,
        ));
    }

    hits
}

/// Returns the 6 Enterprise DevSecOps IaC, Terraform, K8s & Helm coverage categories.
#[must_use]
pub fn devsecops_iac_helm_coverage() -> &'static [&'static str] {
    &[
        "IAC-TERRAFORM-STATE-NSG",
        "IAC-K8S-SECCOMP-PROCMOUNT",
        "IAC-K8S-NETPOL",
        "IAC-DOCKER-COMPOSE",
        "IAC-AZURE-KV-AKS",
        "IAC-GHA-HELM-SECRETS",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn test_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::IacResource,
            language: Language::IaCWorkflow,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 10,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    #[test]
    fn covers_all_10_devsecops_iac_helm_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(devsecops_iac_helm_coverage().len(), 6);
        let n = test_node();
        let fake_helm = concat!("helm_secret_password = \"", "w23_helm_secret_val_999", "\"");
        let vuln_cases = [
            ("backend \"s3\" { encrypt = false }", "fdai-ql/iac-tf-state-plaintext-local-backend", false),
            ("ingress { port = 5432 cidr = \"0.0.0.0/0\" }", "fdai-ql/iac-tf-security-group-egress-all-ssh", false),
            ("seccompProfile: { type: Unconfined }", "fdai-ql/iac-k8s-seccomp-unconfined-apparmor-off", false),
            ("shareProcessNamespace: true", "fdai-ql/iac-k8s-share-process-namespace-root", false),
            ("network_policy_default_deny = false", "fdai-ql/iac-k8s-network-policy-missing-default-deny", false),
            ("pid: \"host\"", "fdai-ql/iac-docker-compose-privileged-sock", false),
            ("network_acls { default_action = \"Allow\" }", "fdai-ql/iac-azure-kv-network-allow-all", false),
            ("private_cluster_enabled = false", "fdai-ql/iac-azure-aks-api-public-no-authorized-ip", false),
            ("on: workflow_run; uses: actions/download-artifact@v4", "fdai-ql/iac-github-actions-artifact-poison", false),
            (fake_helm, "fdai-ql/iac-helm-secret-plaintext-values", true),
        ];
        for (src, expected_rule, expect_redact) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_devsecops_iac_helm_node(&n, src, &low, &low.replace(' ', ""));
            let found = hits.iter().find(|h| h.rule_id == expected_rule);
            assert!(found.is_some(), "expected `{expected_rule}` for `{src}`, got {hits:?}");
            if let Some(h) = found {
                assert_eq!(h.redact_snippet, expect_redact);
            }
        }

        let safe_twins = [
            "backend \"azurerm\" { encrypt = true }",
            "ingress { port = 443 cidr = \"10.0.0.0/16\" }",
            "seccompProfile: { type: RuntimeDefault }",
            "shareProcessNamespace: false",
            "network_policy_default_deny = true",
            "read_only: true",
            "network_acls { default_action = \"Deny\" }",
            "private_cluster_enabled = true",
            "on: pull_request; permissions: { contents: read }",
            "externalSecretRef: keyvault-db-password",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_devsecops_iac_helm_node(&n, src, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
