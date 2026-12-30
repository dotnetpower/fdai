// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Multi-Cloud IaC & Zero-Trust Service Mesh Security Module (`multicloud_iac_security`).
//! Covers AWS Terraform/CFN (8 rules), GCP Terraform (6 rules), and Istio/ArgoCD/Helm/K8s Mesh (6 rules).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, Language, NodeKind};

/// A single Multi-Cloud IaC or Service Mesh security finding emitted by `multicloud_iac_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MultiCloudIacHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub cloud_provider: String,
    pub title: String,
    pub severity: String,
}

impl MultiCloudIacHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        cloud_provider: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            cloud_provider: cloud_provider.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an `IaCWorkflow` EDB node against 20 Multi-Cloud CIS AWS, GCP, and Service Mesh / GitOps rules.
#[must_use]
pub fn evaluate_multicloud_iac_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<MultiCloudIacHit> {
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

    // ── AWS Terraform / CloudFormation (8 rules) ──
    if compact_low.contains("acl=\"public-read\"")
        || compact_low.contains("acl=\"public-read-write\"")
        || compact_low.contains("accesscontrol:publicread")
        || compact_low.contains("block_public_acls=false")
        || compact_low.contains("ignore_public_acls=false")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/aws-iac-s3-public-exposure",
            "CWE-284",
            "CIS-AWS",
            "AWS S3 bucket grants public ACL or disables Public Access Block",
            "error",
        ));
    }

    if (compact_low.contains("\"action\":\"*\"") || compact_low.contains("actions=[\"*\"]"))
        && !lower.contains("deny")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/aws-iac-iam-wildcard-admin",
            "CWE-269",
            "CIS-AWS",
            "AWS IAM policy grants unrestricted wildcard Action:* privilege",
            "error",
        ));
    }

    if (compact_low.contains("from_port=22")
        || compact_low.contains("from_port=3389")
        || compact_low.contains("to_port=22")
        || compact_low.contains("to_port=3389"))
        && (lower.contains("0.0.0.0/0") || lower.contains("::/0"))
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/aws-iac-sg-open-ssh-rdp",
            "CWE-284",
            "CIS-AWS",
            "AWS Security Group exposes SSH (22) or RDP (3389) to 0.0.0.0/0",
            "error",
        ));
    }

    if compact_low.contains("publicly_accessible=true")
        || compact_low.contains("storage_encrypted=false")
        || compact_low.contains("storageencrypted:false")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/aws-iac-rds-public-or-unencrypted",
            "CWE-311",
            "CIS-AWS",
            "AWS RDS database is publicly accessible or disables storage encryption at rest",
            "error",
        ));
    }

    if compact_low.contains("http_tokens=\"optional\"")
        || compact_low.contains("http_tokens='optional'")
        || compact_low.contains("httptokens:optional")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/aws-iac-ec2-imdsv1-allowed",
            "CWE-918",
            "CIS-AWS",
            "AWS EC2 metadata_options allows legacy IMDSv1 (http_tokens=optional); require IMDSv2",
            "error",
        ));
    }

    if compact_low.contains("enable_key_rotation=false")
        || compact_low.contains("enablekeyrotation:false")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/aws-iac-kms-no-rotation",
            "CWE-320",
            "CIS-AWS",
            "AWS KMS customer-managed key disables automatic annual key rotation",
            "warning",
        ));
    }

    if compact_low.contains("enable_logging=false")
        || compact_low.contains("is_multi_region_trail=false")
        || compact_low.contains("enable_log_file_validation=false")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/aws-iac-cloudtrail-disabled",
            "CWE-778",
            "CIS-AWS",
            "AWS CloudTrail disables logging, multi-region coverage, or log-file integrity validation",
            "warning",
        ));
    }

    if compact_low.contains("encrypted=false") && !compact_low.contains("storage_encrypted=false") {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/aws-iac-ebs-unencrypted",
            "CWE-311",
            "CIS-AWS",
            "AWS EBS volume or snapshot disables encryption at rest (encrypted=false)",
            "warning",
        ));
    }

    // ── GCP Terraform (6 rules) ──
    if lower.contains("allusers") || lower.contains("allauthenticatedusers") {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/gcp-iac-public-iam-member",
            "CWE-284",
            "CIS-GCP",
            "GCP IAM or GCS bucket binds allUsers / allAuthenticatedUsers public principal",
            "error",
        ));
    }

    if compact_low.contains("enable_legacy_abac=true")
        || compact_low.contains("issue_client_certificate=true")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/gcp-iac-gke-legacy-auth",
            "CWE-287",
            "CIS-GCP",
            "GCP GKE cluster enables legacy ABAC or static client certificates",
            "error",
        ));
    }

    if lower.contains("source_ranges") && lower.contains("0.0.0.0/0") && !lower.contains("deny") {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/gcp-iac-firewall-open-ingress",
            "CWE-284",
            "CIS-GCP",
            "GCP VPC firewall rule opens ingress to 0.0.0.0/0 internet source range",
            "error",
        ));
    }

    if compact_low.contains("ipv4_enabled=true")
        || compact_low.contains("require_ssl=false")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/gcp-iac-cloudsql-insecure",
            "CWE-319",
            "CIS-GCP",
            "GCP Cloud SQL enables public IPv4 or disables require_ssl transport encryption",
            "error",
        ));
    }

    if compact_low.contains("role=\"roles/owner\"")
        || compact_low.contains("role=\"roles/editor\"")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/gcp-iac-primitive-owner-role",
            "CWE-269",
            "CIS-GCP",
            "GCP IAM assigns overly broad primitive role (roles/owner or roles/editor)",
            "warning",
        ));
    }

    if compact_low.contains("enable_secure_boot=false")
        || compact_low.contains("enable_vtpm=false")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/gcp-iac-shielded-vm-disabled",
            "CWE-693",
            "CIS-GCP",
            "GCP Compute instance disables Shielded VM Secure Boot or vTPM integrity monitoring",
            "warning",
        ));
    }

    // ── Service Mesh (Istio) / GitOps (ArgoCD) / Helm / K8s Zero-Trust (6 rules) ──
    if compact_low.contains("mode:permissive") || compact_low.contains("mode:disable") {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/mesh-istio-mtls-downgrade",
            "CWE-319",
            "ServiceMesh-Istio",
            "Istio PeerAuthentication sets mTLS mode to PERMISSIVE or DISABLE; enforce STRICT mTLS",
            "error",
        ));
    }

    if compact_low.contains("disableadmin:false")
        || (lower.contains("clusterresourcewhitelist") && lower.contains('*'))
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/gitops-argocd-overprivileged",
            "CWE-269",
            "GitOps-ArgoCD",
            "ArgoCD enables built-in admin account or wildcard clusterResourceWhitelist",
            "error",
        ));
    }

    if compact_low.contains("tls.enabled:false")
        || compact_low.contains("auth.enabled:false")
        || compact_low.contains("rbac.create:false")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/helm-values-security-disabled",
            "CWE-319",
            "Helm-IaC",
            "Helm values manifest disables TLS, authentication, or RBAC enforcement",
            "error",
        ));
    }

    if compact_low.contains("egress:[{}]") || compact_low.contains("ingress:[{}]") {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/k8s-netpol-allow-all",
            "CWE-284",
            "ZeroTrust-K8s",
            "Kubernetes NetworkPolicy uses empty wildcard selector ([{}]) allowing unrestricted traffic",
            "warning",
        ));
    }

    if compact_low.starts_with("externalips:") || compact_low.starts_with("hostaliases:") {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/k8s-externalips-mitm",
            "CWE-290",
            "ZeroTrust-K8s",
            "Kubernetes Service/Pod sets externalIPs or hostAliases enabling cluster MITM interception",
            "error",
        ));
    }

    if compact_low.contains("pod-security.kubernetes.io/enforce:privileged")
        || compact_low.contains("pod-security.kubernetes.io/enforce:\"privileged\"")
    {
        hits.push(MultiCloudIacHit::new(
            "fdai-ql/k8s-psa-privileged-namespace",
            "CWE-250",
            "ZeroTrust-K8s",
            "Kubernetes namespace enforces privileged Pod Security Admission profile instead of restricted",
            "warning",
        ));
    }

    hits
}

/// Returns true if an IaC line is a candidate for Wave-13 Multi-Cloud / Mesh / GitOps checks.
#[must_use]
pub fn is_multicloud_iac_candidate_line(lower: &str, compact_low: &str) -> bool {
    compact_low.contains("public-read")
        || compact_low.contains("publicread")
        || compact_low.contains("block_public_acls=false")
        || compact_low.contains("ignore_public_acls=false")
        || compact_low.contains("\"action\":\"*\"")
        || compact_low.contains("actions=[\"*\"]")
        || compact_low.contains("from_port=22")
        || compact_low.contains("from_port=3389")
        || compact_low.contains("to_port=22")
        || compact_low.contains("to_port=3389")
        || compact_low.contains("publicly_accessible=true")
        || compact_low.contains("storage_encrypted=false")
        || compact_low.contains("storageencrypted:false")
        || compact_low.contains("http_tokens=")
        || compact_low.contains("httptokens:")
        || compact_low.contains("enable_key_rotation=false")
        || compact_low.contains("enablekeyrotation:false")
        || compact_low.contains("enable_logging=false")
        || compact_low.contains("is_multi_region_trail=false")
        || compact_low.contains("enable_log_file_validation=false")
        || compact_low.contains("encrypted=false")
        || lower.contains("allusers")
        || lower.contains("allauthenticatedusers")
        || compact_low.contains("enable_legacy_abac=true")
        || compact_low.contains("issue_client_certificate=true")
        || lower.contains("source_ranges")
        || compact_low.contains("ipv4_enabled=true")
        || compact_low.contains("require_ssl=false")
        || compact_low.contains("roles/owner")
        || compact_low.contains("roles/editor")
        || compact_low.contains("enable_secure_boot=false")
        || compact_low.contains("enable_vtpm=false")
        || compact_low.contains("mode:permissive")
        || compact_low.contains("mode:disable")
        || compact_low.contains("disableadmin:false")
        || lower.contains("clusterresourcewhitelist")
        || compact_low.contains("tls.enabled:false")
        || compact_low.contains("auth.enabled:false")
        || compact_low.contains("rbac.create:false")
        || compact_low.contains("egress:[{}]")
        || compact_low.contains("ingress:[{}]")
        || compact_low.starts_with("externalips:")
        || compact_low.starts_with("hostaliases:")
        || compact_low.contains("pod-security.kubernetes.io/enforce:")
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
    fn covers_all_20_multicloud_aws_gcp_mesh_gitops_rules_with_zero_fp_safe_twins() {
        let cases = [
            ("acl = \"public-read\"", "fdai-ql/aws-iac-s3-public-exposure"),
            ("actions = [\"*\"]", "fdai-ql/aws-iac-iam-wildcard-admin"),
            ("from_port = 22 # cidr 0.0.0.0/0", "fdai-ql/aws-iac-sg-open-ssh-rdp"),
            ("publicly_accessible = true", "fdai-ql/aws-iac-rds-public-or-unencrypted"),
            ("http_tokens = \"optional\"", "fdai-ql/aws-iac-ec2-imdsv1-allowed"),
            ("enable_key_rotation = false", "fdai-ql/aws-iac-kms-no-rotation"),
            ("enable_logging = false", "fdai-ql/aws-iac-cloudtrail-disabled"),
            ("encrypted = false", "fdai-ql/aws-iac-ebs-unencrypted"),
            ("member = \"allUsers\"", "fdai-ql/gcp-iac-public-iam-member"),
            ("enable_legacy_abac = true", "fdai-ql/gcp-iac-gke-legacy-auth"),
            ("source_ranges = [\"0.0.0.0/0\"]", "fdai-ql/gcp-iac-firewall-open-ingress"),
            ("require_ssl = false", "fdai-ql/gcp-iac-cloudsql-insecure"),
            ("role = \"roles/owner\"", "fdai-ql/gcp-iac-primitive-owner-role"),
            ("enable_secure_boot = false", "fdai-ql/gcp-iac-shielded-vm-disabled"),
            ("mode: PERMISSIVE", "fdai-ql/mesh-istio-mtls-downgrade"),
            ("disableAdmin: false", "fdai-ql/gitops-argocd-overprivileged"),
            ("tls.enabled: false", "fdai-ql/helm-values-security-disabled"),
            ("egress: [{}]", "fdai-ql/k8s-netpol-allow-all"),
            ("externalIPs: [\"1.2.3.4\"]", "fdai-ql/k8s-externalips-mitm"),
            ("pod-security.kubernetes.io/enforce: privileged", "fdai-ql/k8s-psa-privileged-namespace"),
        ];
        for (line, expected) in cases {
            let n = iac_node();
            let low = line.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_multicloud_iac_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {line}"
            );
        }

        let safe_twins = [
            "block_public_acls = true",
            "http_tokens = \"required\"",
            "storage_encrypted = true",
            "enable_key_rotation = true",
            "enable_secure_boot = true",
            "mode: STRICT",
            "pod-security.kubernetes.io/enforce: restricted",
            "tls.enabled: true",
        ];
        for safe in safe_twins {
            let n = iac_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_multicloud_iac_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

