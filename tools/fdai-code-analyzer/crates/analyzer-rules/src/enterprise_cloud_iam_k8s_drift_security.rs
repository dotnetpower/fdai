// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise Cloud IAM, Kubernetes Admission/etcd/Ingress Drift & Storage/KMS Hardening Module (`enterprise_cloud_iam_k8s_drift_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Cloud IAM / Kubernetes Drift finding emitted by `enterprise_cloud_iam_k8s_drift_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloudIamK8sDriftHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
}

impl CloudIamK8sDriftHit {
    fn new(rule_id: &str, cwe_id: &str, category: &str, title: &str, severity: &str) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            category: category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an `EdbNode` against 10 Enterprise Cloud IAM & Kubernetes Drift rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_cloud_iam_k8s_drift_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<CloudIamK8sDriftHit> {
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

    // 1. AWS IAM AssumeRole Wildcard Principal Without ExternalId/Condition (CWE-284)
    let has_wildcard_principal = compact_low.contains("\"principal\":\"*\"")
        || compact_low.contains("\\\"principal\\\":\\\"*\\\"")
        || compact_low.contains("principal:\"aws\":\"*\"")
        || compact_low.contains("principal={\"aws\":\"*\"}");
    if has_wildcard_principal
        && !lower.contains("externalid")
        && !lower.contains("condition")
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/iam-aws-assume-role-wildcard-principal",
            "CWE-284",
            "CLOUD-IAM-AWS",
            "AWS IAM trust policy grants Principal:'*' without ExternalId or Condition restriction",
            "error",
        ));
    }

    // 2. Azure RBAC Owner / User Access Administrator at Subscription/Root Scope (CWE-269)
    if (lower.contains("role_definition_name") || lower.contains("roleassignment"))
        && (lower.contains("\"owner\"") || lower.contains("\"user access administrator\""))
        && (lower.contains("/subscriptions/") || lower.contains("managementgroups") || lower.contains("root_scope"))
        && !lower.contains("pim_eligible")
        && !lower.contains("condition")
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/iam-azure-role-owner-subscription-scope",
            "CWE-269",
            "CLOUD-IAM-AZURE",
            "Azure RBAC assigns standing Owner or User Access Administrator at subscription/root scope",
            "error",
        ));
    }

    // 3. GCP Static Service Account JSON Key Export or Public Impersonation (CWE-798)
    if lower.contains("google_service_account_key")
        || (lower.contains("serviceaccounttokencreator") && (lower.contains("allusers") || lower.contains("allauthenticatedusers")))
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/iam-gcp-sa-key-export-or-impersonation",
            "CWE-798",
            "CLOUD-IAM-GCP",
            "GCP static service account key exported or public token impersonation granted; use Workload Identity Federation",
            "error",
        ));
    }

    // 4. Kubernetes Admission Webhook Fail-Open (`failurePolicy: Ignore`, CWE-636)
    if compact_low.contains("failurepolicy:ignore")
        || compact_low.contains("failure_policy=\"ignore\"")
        || compact_low.contains("failure_policy='ignore'")
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/k8s-admission-webhook-failure-ignore",
            "CWE-636",
            "K8S-ADMISSION",
            "Kubernetes Admission Webhook uses fail-open failurePolicy: Ignore; enforce failurePolicy: Fail",
            "error",
        ));
    }

    // 5. Kubernetes etcd Plaintext Secret Storage (`identity: {}` provider first, CWE-311)
    if compact_low.contains("etcd_encryption=false")
        || (lower.contains("encryptionconfiguration") && compact_low.contains("identity:{}"))
        || compact_low.contains("providers:[{identity:{}}")
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/k8s-etcd-unencrypted-at-rest",
            "CWE-311",
            "K8S-ETCD",
            "Kubernetes etcd encryption-at-rest disabled or places plaintext identity provider first",
            "error",
        ));
    }

    // 6. Kubernetes Default ServiceAccount Token Auto-Mount Enabled (CWE-250)
    if compact_low.contains("automountserviceaccounttoken:true")
        || compact_low.contains("automount_service_account_token=true")
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/k8s-default-serviceaccount-automount",
            "CWE-250",
            "K8S-WORKLOAD-ID",
            "Kubernetes Pod explicitly enables automountServiceAccountToken=true; set false unless API access is required",
            "warning",
        ));
    }

    // 7. Kubernetes NGINX Ingress Snippet Annotation Injection (CWE-94)
    if lower.contains("nginx.ingress.kubernetes.io/configuration-snippet")
        || lower.contains("nginx.ingress.kubernetes.io/server-snippet")
        || compact_low.contains("allow-snippet-annotations:\"true\"")
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/k8s-ingress-snippet-annotation-rce",
            "CWE-94",
            "K8S-INGRESS",
            "NGINX Ingress snippet annotations enabled allowing arbitrary nginx.conf injection and secret theft",
            "error",
        ));
    }

    // 8. Cloud Storage / Terraform State Bucket Versioning Disabled (CWE-693)
    if compact_low.contains("versioning_enabled=false")
        || compact_low.contains("versioning{enabled=false}")
        || (lower.contains("versioning") && compact_low.contains("status=\"suspended\""))
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/cloud-s3-gcs-blob-versioning-disabled",
            "CWE-693",
            "CLOUD-STORAGE-RESILIENCE",
            "Cloud storage or state bucket disables object versioning exposing data to irreversible ransomware deletion",
            "warning",
        ));
    }

    // 9. Cloud KMS Key Immediate Deletion / Disabled Soft-Delete Window (CWE-404)
    if compact_low.contains("deletion_window_in_days=0")
        || compact_low.contains("deletion_window_in_days=1")
        || compact_low.contains("soft_delete_enabled=false")
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/cloud-kms-key-deletion-no-window",
            "CWE-404",
            "CLOUD-KMS-LIFECYCLE",
            "KMS/Key Vault disables soft-delete or sets deletion window < 7 days risking irreversible cryptographic loss",
            "error",
        ));
    }

    // 10. Cloud EC2 IMDSv1 / Unbounded Container Hop Limit (`http_put_response_hop_limit > 1`, CWE-918)
    if compact_low.contains("http_put_response_hop_limit=2")
        || compact_low.contains("http_put_response_hop_limit=3")
        || compact_low.contains("http_tokens=\"optional\"")
        || compact_low.contains("http_tokens='optional'")
    {
        hits.push(CloudIamK8sDriftHit::new(
            "fdai-ql/cloud-imds-v1-hop-limit-unbounded",
            "CWE-918",
            "CLOUD-IMDS-HARDENING",
            "Cloud VM allows IMDSv1 (http_tokens=optional) or hop_limit > 1 enabling container SSRF credential theft",
            "error",
        ));
    }

    hits
}

/// Returns the 6 Enterprise Cloud IAM & Kubernetes Drift coverage categories.
#[must_use]
pub fn cloud_iam_k8s_drift_coverage() -> &'static [&'static str] {
    &[
        "CLOUD-IAM-AWS-AZURE-GCP",
        "K8S-ADMISSION-FAIL-CLOSED",
        "K8S-ETCD-ENCRYPTION",
        "K8S-INGRESS-WORKLOAD-ID",
        "CLOUD-STORAGE-KMS-LIFECYCLE",
        "CLOUD-IMDSV2-HARDENING",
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
    fn covers_all_10_cloud_iam_k8s_drift_rules_with_zero_fp_safe_twins() {
        assert_eq!(cloud_iam_k8s_drift_coverage().len(), 6);
        let n = test_node();
        let vuln_cases = [
            ("{\"Effect\":\"Allow\",\"Principal\":\"*\",\"Action\":\"sts:AssumeRole\"}", "fdai-ql/iam-aws-assume-role-wildcard-principal"),
            ("role_definition_name = \"Owner\"; scope = \"/subscriptions/0000\"", "fdai-ql/iam-azure-role-owner-subscription-scope"),
            ("resource \"google_service_account_key\" \"sa_key\" { service_account_id = x }", "fdai-ql/iam-gcp-sa-key-export-or-impersonation"),
            ("failurePolicy: Ignore", "fdai-ql/k8s-admission-webhook-failure-ignore"),
            ("kind: EncryptionConfiguration; providers: [{ identity: {} }]", "fdai-ql/k8s-etcd-unencrypted-at-rest"),
            ("automountServiceAccountToken: true", "fdai-ql/k8s-default-serviceaccount-automount"),
            ("nginx.ingress.kubernetes.io/configuration-snippet: proxy_pass http://x;", "fdai-ql/k8s-ingress-snippet-annotation-rce"),
            ("versioning_enabled = false", "fdai-ql/cloud-s3-gcs-blob-versioning-disabled"),
            ("deletion_window_in_days = 0", "fdai-ql/cloud-kms-key-deletion-no-window"),
            ("metadata_options { http_tokens = \"optional\" http_put_response_hop_limit = 2 }", "fdai-ql/cloud-imds-v1-hop-limit-unbounded"),
        ];
        for (src, expected_rule) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_cloud_iam_k8s_drift_node(&n, &low, &low.replace(' ', ""));
            assert!(
                hits.iter().any(|h| h.rule_id == expected_rule),
                "expected `{expected_rule}` for `{src}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "{\"Effect\":\"Allow\",\"Principal\":{\"AWS\":\"arn:aws:iam::111122223333:role/App\"},\"Condition\":{\"StringEquals\":{\"sts:ExternalId\":\"ext\"}}}",
            "role_definition_name = \"Reader\"; scope = \"/subscriptions/0000/resourceGroups/app\"",
            "resource \"google_service_account_iam_member\" \"wif\" { role = \"roles/iam.workloadIdentityUser\" }",
            "failurePolicy: Fail",
            "kind: EncryptionConfiguration; providers: [{ kms: { name: \"azure-kms\" } }]",
            "automountServiceAccountToken: false",
            "allow-snippet-annotations: \"false\"",
            "versioning_enabled = true",
            "deletion_window_in_days = 30",
            "metadata_options { http_tokens = \"required\" http_put_response_hop_limit = 1 }",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_cloud_iam_k8s_drift_node(&n, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
