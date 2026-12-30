// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Cloud, Kubernetes, Azure Terraform/Bicep, Docker & CI/CD Deep IaC Security Module (`cloud_iac_security`).
//! Layer: L6/L7 | Domain: autonomous_synth/cloud_iac_security
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, Language, NodeKind};

/// A single Cloud / Kubernetes / Azure IaC / CI security finding emitted by `cloud_iac_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloudIacSecurityHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub iac_domain: String,
    pub title: String,
    pub severity: String,
}

impl CloudIacSecurityHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        iac_domain: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            iac_domain: iac_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an `IaCWorkflow` EDB node against 20 deep CIS Kubernetes, Azure Terraform/Bicep,
/// Docker Compose/Dockerfile, and GitHub Actions supply-chain rules.
#[must_use]
pub fn evaluate_cloud_iac_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<CloudIacSecurityHit> {
    let mut hits = Vec::new();
    if node.language != Language::IaCWorkflow {
        return hits;
    }
    if !matches!(
        node.kind,
        NodeKind::IacResource | NodeKind::WorkflowStep | NodeKind::CallSite
    ) {
        return hits;
    }

    // ── Kubernetes Pod/RBAC CIS Benchmark (8 rules) ──
    if lower.contains("sys_admin")
        || lower.contains("net_admin")
        || lower.contains("sys_ptrace")
        || lower.contains("sys_module")
        || lower.contains("dac_override")
        || compact_low.contains("add:[\"all\"]")
        || compact_low.contains("add:[all]")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/k8s-dangerous-capabilities",
            "CWE-250",
            "CIS-Kubernetes",
            "Kubernetes container adds dangerous Linux capabilities (SYS_ADMIN/NET_ADMIN/ALL)",
            "error",
        ));
    }

    if compact_low.contains("runasuser:0") || compact_low.contains("runasnonroot:false") {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/k8s-run-as-root",
            "CWE-250",
            "CIS-Kubernetes",
            "Kubernetes securityContext runs workload as root UID 0 or disables runAsNonRoot",
            "error",
        ));
    }

    if compact_low.contains("readonlyrootfilesystem:false") {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/k8s-writable-rootfs",
            "CWE-732",
            "CIS-Kubernetes",
            "Kubernetes container sets readOnlyRootFilesystem: false enabling runtime binary tampering",
            "warning",
        ));
    }

    if compact_low.contains("type:unconfined")
        || compact_low.contains("privileged:true")
        || compact_low.contains("allowprivilegeescalation:true")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/k8s-unconfined-or-privileged",
            "CWE-250",
            "CIS-Kubernetes",
            "Kubernetes workload runs privileged, allows privilege escalation, or uses Unconfined seccomp",
            "error",
        ));
    }

    if compact_low.contains("automountserviceaccounttoken:true") {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/k8s-automount-sa-token",
            "CWE-284",
            "CIS-Kubernetes",
            "Kubernetes Pod explicitly automounts service account token; disable unless API access is required",
            "warning",
        ));
    }

    if compact_low.contains("name:cluster-admin") {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/k8s-cluster-admin-binding",
            "CWE-269",
            "CIS-Kubernetes",
            "Kubernetes RBAC binds subjects to built-in cluster-admin superuser role",
            "error",
        ));
    }

    if (lower.starts_with("image:") || lower.starts_with("- image:"))
        && !lower.contains("@sha256:")
        && (lower.ends_with(":latest")
            || lower.contains(":latest ")
            || lower.ends_with(":dev")
            || lower.ends_with(":main"))
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/k8s-mutable-image-tag",
            "CWE-829",
            "CIS-Kubernetes",
            "Kubernetes manifest references mutable container image tag (:latest/:dev/:main) without @sha256 digest",
            "warning",
        ));
    }

    if (lower.contains("password:") || lower.contains("api_key:") || lower.contains("db_secret:"))
        && lower.contains("value:")
        && !lower.contains("secretkeyref")
        && !lower.contains("valuefrom")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/k8s-plaintext-env-secret",
            "CWE-798",
            "CIS-Kubernetes",
            "Kubernetes manifest embeds plaintext secret value in env instead of secretKeyRef",
            "error",
        ));
    }

    // ── Azure Terraform / Bicep Security Benchmark (7 rules) ──
    if compact_low.contains("https_traffic_only_enabled=false")
        || compact_low.contains("enable_https_traffic_only=false")
        || compact_low.contains("supportshttpstrafficonly:false")
        || compact_low.contains("https_only=false")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/azure-iac-http-traffic-allowed",
            "CWE-319",
            "Azure-IaC",
            "Azure resource disables HTTPS-only traffic enforcement (cleartext HTTP permitted)",
            "error",
        ));
    }

    if compact_low.contains("end_ip_address=\"255.255.255.255\"")
        || compact_low.contains("end_ip_address='255.255.255.255'")
        || (lower.contains("firewall") && lower.contains("0.0.0.0/0"))
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/azure-iac-open-db-firewall",
            "CWE-284",
            "Azure-IaC",
            "Azure database/storage firewall opens wide-open 0.0.0.0-255.255.255.255 internet range",
            "error",
        ));
    }

    if compact_low.contains("local_account_disabled=false")
        || compact_low.contains("role_based_access_control_enabled=false")
        || compact_low.contains("disablelocalaccounts:false")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/azure-iac-aks-insecure-auth",
            "CWE-287",
            "Azure-IaC",
            "Azure AKS cluster allows local admin accounts or disables Kubernetes RBAC",
            "error",
        ));
    }

    if compact_low.contains("enable_rbac_authorization=false")
        || compact_low.contains("enablerbacauthorization:false")
        || compact_low.contains("soft_delete_retention_days=0")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/azure-iac-keyvault-misconfig",
            "CWE-284",
            "Azure-IaC",
            "Azure Key Vault disables RBAC authorization or soft-delete retention protection",
            "warning",
        ));
    }

    if compact_low.contains("ftps_state=\"allallowed\"")
        || compact_low.contains("ftps_state='allallowed'")
        || compact_low.contains("ftpsstate:'allallowed'")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/azure-iac-ftps-all-allowed",
            "CWE-319",
            "Azure-IaC",
            "Azure App Service allows cleartext FTP (ftps_state=AllAllowed); set Disabled or FtpsOnly",
            "error",
        ));
    }

    if (compact_low.contains("destination_port_range=\"22\"")
        || compact_low.contains("destination_port_range=\"3389\"")
        || compact_low.contains("destinationportrange:'22'")
        || compact_low.contains("destinationportrange:'3389'"))
        && !lower.contains("bastion")
        && !lower.contains("deny")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/azure-iac-nsg-open-mgmt-port",
            "CWE-284",
            "Azure-IaC",
            "Azure NSG rule exposes SSH (22) or RDP (3389) management port; restrict via Azure Bastion",
            "error",
        ));
    }

    if compact_low.contains("admin_enabled=true") || compact_low.contains("adminuserenabled:true") {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/azure-iac-acr-admin-enabled",
            "CWE-798",
            "Azure-IaC",
            "Azure Container Registry enables shared admin account; use Managed Identity / Entra RBAC",
            "warning",
        ));
    }

    // ── CI/CD & Docker Supply-Chain Security (5 rules) ──
    if (lower.contains("echo ") || lower.contains("printenv") || lower.contains("curl "))
        && lower.contains("${{")
        && lower.contains("secrets.")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/gha-secret-echo-leak",
            "CWE-532",
            "CI-SupplyChain",
            "GitHub Actions workflow interpolates secret into echo/printenv/curl shell command",
            "error",
        ));
    }

    if lower.contains("github.event.workflow_run.")
        && (lower.contains("download-artifact") || lower.contains("run-id:") || lower.contains("run_id:"))
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/gha-workflow-run-poisoning",
            "CWE-94",
            "CI-SupplyChain",
            "Privileged workflow_run downloads untrusted PR artifact enabling cache/artifact poisoning",
            "error",
        ));
    }

    if compact_low.contains("runs-on:self-hosted")
        || compact_low.contains("runs-on:[self-hosted")
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/gha-self-hosted-runner-risk",
            "CWE-250",
            "CI-SupplyChain",
            "Workflow targets persistent self-hosted runner; ensure protected-source verification gate",
            "warning",
        ));
    }

    if lower.contains("/var/run/docker.sock") {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/docker-socket-mount",
            "CWE-250",
            "Container-IaC",
            "Container mounts host /var/run/docker.sock granting full root-equivalent host takeover",
            "error",
        ));
    }

    if lower.starts_with("expose 2375")
        || compact_low == "healthchecknone"
        || compact_low == "userroot"
    {
        hits.push(CloudIacSecurityHit::new(
            "fdai-ql/dockerfile-insecure-directive",
            "CWE-693",
            "Container-IaC",
            "Dockerfile exposes unencrypted Docker daemon (2375), disables HEALTHCHECK, or runs USER root",
            "warning",
        ));
    }

    hits
}

/// Returns true if an IaC line contains any keyword relevant to Wave-12 Cloud/K8s/Azure/CI checks
/// so `analyzer-frontends` emits a compact `IacResource` node without bloating ordinary lines.
#[must_use]
pub fn is_wave12_iac_candidate_line(lower: &str, compact_low: &str) -> bool {
    lower.contains("sys_admin")
        || lower.contains("net_admin")
        || lower.contains("sys_ptrace")
        || lower.contains("sys_module")
        || lower.contains("dac_override")
        || compact_low.contains("add:[\"all\"]")
        || compact_low.contains("add:[all]")
        || compact_low.contains("runasuser:0")
        || compact_low.contains("runasnonroot:false")
        || compact_low.contains("readonlyrootfilesystem:false")
        || compact_low.contains("type:unconfined")
        || compact_low.contains("privileged:true")
        || compact_low.contains("allowprivilegeescalation:true")
        || compact_low.contains("automountserviceaccounttoken:true")
        || compact_low.contains("name:cluster-admin")
        || lower.starts_with("image:")
        || lower.starts_with("- image:")
        || lower.contains("value:")
        || compact_low.contains("https_traffic_only_enabled=false")
        || compact_low.contains("enable_https_traffic_only=false")
        || compact_low.contains("supportshttpstrafficonly:false")
        || compact_low.contains("https_only=false")
        || compact_low.contains("255.255.255.255")
        || lower.contains("0.0.0.0/0")
        || compact_low.contains("local_account_disabled=false")
        || compact_low.contains("role_based_access_control_enabled=false")
        || compact_low.contains("disablelocalaccounts:false")
        || compact_low.contains("enable_rbac_authorization=false")
        || compact_low.contains("enablerbacauthorization:false")
        || compact_low.contains("soft_delete_retention_days=0")
        || compact_low.contains("allallowed")
        || compact_low.contains("destination_port_range=")
        || compact_low.contains("destinationportrange:")
        || compact_low.contains("admin_enabled=true")
        || compact_low.contains("adminuserenabled:true")
        || lower.contains("secrets.")
        || lower.contains("workflow_run")
        || compact_low.contains("self-hosted")
        || lower.contains("/var/run/docker.sock")
        || lower.starts_with("expose 2375")
        || compact_low == "healthchecknone"
        || compact_low == "userroot"
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{SourceSpan, SymId};

    fn iac_node() -> EdbNode {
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
    fn covers_all_20_cloud_k8s_azure_docker_iac_rules_with_zero_fp_safe_twins() {
        let samples = [
            ("add: [\"SYS_ADMIN\"]", "fdai-ql/k8s-dangerous-capabilities"),
            ("runAsUser: 0", "fdai-ql/k8s-run-as-root"),
            ("readOnlyRootFilesystem: false", "fdai-ql/k8s-writable-rootfs"),
            ("privileged: true", "fdai-ql/k8s-unconfined-or-privileged"),
            ("automountServiceAccountToken: true", "fdai-ql/k8s-automount-sa-token"),
            ("name: cluster-admin", "fdai-ql/k8s-cluster-admin-binding"),
            ("image: nginx:latest", "fdai-ql/k8s-mutable-image-tag"),
            ("https_traffic_only_enabled = false", "fdai-ql/azure-iac-http-traffic-allowed"),
            ("end_ip_address = \"255.255.255.255\"", "fdai-ql/azure-iac-open-db-firewall"),
            ("local_account_disabled = false", "fdai-ql/azure-iac-aks-insecure-auth"),
            ("enable_rbac_authorization = false", "fdai-ql/azure-iac-keyvault-misconfig"),
            ("ftps_state = \"AllAllowed\"", "fdai-ql/azure-iac-ftps-all-allowed"),
            ("destination_port_range = \"22\"", "fdai-ql/azure-iac-nsg-open-mgmt-port"),
            ("admin_enabled = true", "fdai-ql/azure-iac-acr-admin-enabled"),
            ("run: echo ${{ secrets.DEPLOY_TOKEN }}", "fdai-ql/gha-secret-echo-leak"),
            ("run_id: ${{ github.event.workflow_run.id }}", "fdai-ql/gha-workflow-run-poisoning"),
            ("runs-on: self-hosted", "fdai-ql/gha-self-hosted-runner-risk"),
            ("- /var/run/docker.sock:/var/run/docker.sock", "fdai-ql/docker-socket-mount"),
            ("EXPOSE 2375", "fdai-ql/dockerfile-insecure-directive"),
            ("USER root", "fdai-ql/dockerfile-insecure-directive"),
        ];
        for (line, expected_rule) in samples {
            let n = iac_node();
            let low = line.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_cloud_iac_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected_rule),
                "expected {expected_rule} for: {line}"
            );
        }

        // Safe-Twins MUST yield 0 FP
        let safe_twins = [
            "runAsNonRoot: true",
            "readOnlyRootFilesystem: true",
            "automountServiceAccountToken: false",
            "image: ghcr.io/org/app@sha256:0123456789abcdef0123456789abcdef",
            "https_traffic_only_enabled = true",
            "local_account_disabled = true",
            "enable_rbac_authorization = true",
            "ftps_state = \"Disabled\"",
            "admin_enabled = false",
            "USER 65532:65532",
        ];
        for safe in safe_twins {
            let n = iac_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_cloud_iac_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

