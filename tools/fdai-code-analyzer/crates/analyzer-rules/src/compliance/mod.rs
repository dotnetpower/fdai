// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! OWASP Top 10 (2021/2025), CWE Top 25 (2024/2025), MITRE CWE 5.0 Compliance Metadata,
//! Auto-Remediation Patch Templates (`SARIF fixes[]`), and Audited Inline Suppression Engine.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CweComplianceMeta {
    pub cwe_id: &'static str,
    pub cwe_name: &'static str,
    pub owasp_top10: &'static str,
    pub cwe_top25_rank: Option<u8>,
    pub fix_summary: &'static str,
    pub fix_example: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineSuppressionDirective {
    pub rule_id: String,
    pub reason: String,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuppressedFindingRecord {
    pub finding_id: String,
    pub rule_id: String,
    pub cwe_id: String,
    pub file: String,
    pub line: u32,
    pub reason: String,
    pub kind: String,
}

/// Authoritative Wave-8 MITRE CWE 5.0 + OWASP Top 10 + CWE Top 25 catalog (52+ CWEs).
mod table_part1;
mod table_part2;
use table_part1::CWE_COMPLIANCE_CATALOG_PART1;
use table_part2::CWE_COMPLIANCE_CATALOG_PART2;

pub static CWE_COMPLIANCE_CATALOG: std::sync::LazyLock<Vec<CweComplianceMeta>> =
    std::sync::LazyLock::new(|| {
        let mut all = Vec::with_capacity(
            CWE_COMPLIANCE_CATALOG_PART1.len() + CWE_COMPLIANCE_CATALOG_PART2.len(),
        );
        all.extend_from_slice(CWE_COMPLIANCE_CATALOG_PART1);
        all.extend_from_slice(CWE_COMPLIANCE_CATALOG_PART2);
        all
    });


/// Filters findings by `--rule-pack all|cwe-top25|owasp|owasp-api|ai-llm|crypto|iac|k8s|azure-iac|multicloud|supply-chain|frameworks|mobile-serverless|pqc|agentic-mcp|privacy-compliance|distributed|mlops-data|embedded-ot|smart-contract|browser-client|identity-iam|observability-audit|runtime-kernel|policy-vault-db|mitre-attack|provenance-signing|network-gateway|finops-safety|multitenant-saas|cicd-top10|memory-concurrency|genai-rag-atlas|realtime-rpc|zerotrust-mesh|pki-kms-hsm|tool-isolation|secrets`.
#[must_use]
pub fn matches_rule_pack(pack: &str, rule_id: &str, cwe_id: &str) -> bool {
    match pack.trim().to_ascii_lowercase().as_str() {
        "" | "all" => true,
        "cwe-top25" | "top25" => lookup_cwe_meta(cwe_id).is_some_and(|m| m.cwe_top25_rank.is_some()),
        "owasp" | "owasp-top10" => lookup_cwe_meta(cwe_id).is_some_and(|m| m.owasp_top10.starts_with('A')),
        "owasp-api" | "api" | "web-api" => {
            rule_id.contains("/api-")
                || rule_id.contains("/client-")
                || rule_id.contains("idor")
                || rule_id.contains("cors")
                || rule_id.contains("graphql")
                || rule_id.contains("jwt")
                || rule_id.contains("mass-assignment")
                || cwe_id.eq_ignore_ascii_case("CWE-639")
                || cwe_id.eq_ignore_ascii_case("CWE-942")
        }
        "ai-llm" | "llm" | "ai" => {
            rule_id.contains("llm-")
                || rule_id.contains("ml-")
                || rule_id.contains("mlops-")
                || rule_id.contains("mcp-")
                || rule_id.contains("agent-")
                || rule_id.contains("/genai-")
                || cwe_id.eq_ignore_ascii_case("CWE-74")
                || cwe_id.eq_ignore_ascii_case("CWE-285")
                || cwe_id.eq_ignore_ascii_case("CWE-754")
        }
        "crypto" | "tls" => {
            rule_id.contains("crypto-")
                || rule_id.contains("pqc-")
                || rule_id.contains("tls")
                || rule_id.contains("prng")
                || rule_id.contains("hash")
                || rule_id.contains("jwt")
                || matches!(
                    cwe_id,
                    "CWE-295"
                        | "CWE-297"
                        | "CWE-319"
                        | "CWE-320"
                        | "CWE-323"
                        | "CWE-326"
                        | "CWE-327"
                        | "CWE-328"
                        | "CWE-329"
                        | "CWE-330"
                        | "CWE-337"
                        | "CWE-338"
                        | "CWE-347"
                        | "CWE-757"
                        | "CWE-780"
                        | "CWE-916"
                )
        }
        "pqc" | "quantum" | "cbom" => rule_id.contains("/pqc-"),
        "agentic-mcp" | "agentic" | "mcp" => rule_id.contains("/mcp-") || rule_id.contains("/agent-"),
        "privacy-compliance" | "privacy" | "pci" | "gdpr" | "hipaa" => {
            rule_id.contains("/pci-")
                || rule_id.contains("/gdpr-")
                || rule_id.contains("/hipaa-")
                || rule_id.contains("/fintech-")
                || rule_id.contains("/privacy-")
        }
        "distributed" | "messaging" | "resilience" => rule_id.contains("/dist-"),
        "mlops-data" | "mlops" | "data" => rule_id.contains("/mlops-"),
        "embedded-ot" | "embedded" | "iot" | "ot" => {
            rule_id.contains("/iot-") || rule_id.contains("/ot-") || rule_id.contains("/embedded-")
        }
        "smart-contract" | "web3" | "ledger" => {
            rule_id.contains("/sc-reentrancy")
                || rule_id.contains("/sc-tx-origin")
                || rule_id.contains("/sc-delegatecall")
                || rule_id.contains("/sc-selfdestruct")
                || rule_id.contains("/sc-weak-onchain")
                || rule_id.contains("/sc-solana")
                || rule_id.contains("/sc-ecrecover")
                || rule_id.contains("/sc-price-oracle")
                || rule_id.contains("/sc-unchecked-ledger")
                || rule_id.contains("/sc-private-key")
        }
        "browser-client" | "browser" | "wasm" | "client" => rule_id.contains("/client-"),
        "identity-iam" | "iam" | "oidc" | "webauthn" => rule_id.contains("/iam-"),
        "observability-audit" | "observability" | "siem" | "audit" => rule_id.contains("/obs-"),
        "runtime-kernel" | "kernel" | "ebpf" | "runtime" => rule_id.contains("/rt-"),
        "policy-vault-db" | "opa" | "vault" | "database" => {
            rule_id.contains("/db-")
                || rule_id.contains("/vault-")
                || rule_id.contains("/opa-")
                || rule_id.contains("/policy-")
        }
        "mitre-attack" | "attack" | "threat-hunt" => rule_id.contains("/attck-"),
        "provenance-signing" | "provenance" | "slsa" | "cosign" => rule_id.contains("/prov-"),
        "network-gateway" | "gateway" | "ingress" | "waf" => rule_id.contains("/net-"),
        "finops-safety" | "finops" | "safeguards" => {
            rule_id.contains("/finops-") || rule_id.contains("/safety-")
        }
        "multitenant-saas" | "multitenant" | "saas-isolation" => rule_id.contains("/mt-"),
        "cicd-top10" | "cicd" | "github-actions" => {
            rule_id.contains("/cicd-") || rule_id.contains("gha-")
        }
        "memory-concurrency" | "mem-conc" | "toctou" | "race" => {
            rule_id.contains("/mem-") || rule_id.contains("/conc-")
        }
        "genai-rag-atlas" | "atlas" | "rag-security" | "model-supply-chain" => {
            rule_id.contains("/genai-")
        }
        "realtime-rpc" | "graphql" | "grpc" | "websocket" => rule_id.contains("/rpc-"),
        "zerotrust-mesh" | "zerotrust" | "spiffe" | "mesh" => rule_id.contains("/zt-"),
        "pki-kms-hsm" | "pki" | "kms" | "hsm" | "x509" => rule_id.contains("/pki-"),
        "tool-isolation" | "computer-use" | "sandbox" => rule_id.contains("/tool-iso-"),
        "iac" | "cloud" => {
            rule_id.contains("iac-")
                || rule_id.contains("k8s-")
                || rule_id.contains("azure-iac-")
                || rule_id.contains("aws-iac-")
                || rule_id.contains("gcp-iac-")
                || rule_id.contains("mesh-")
                || rule_id.contains("gitops-")
                || rule_id.contains("helm-")
                || rule_id.contains("gha-")
                || rule_id.contains("docker")
        }
        "k8s" | "kubernetes" => rule_id.contains("k8s-") || rule_id.contains("mesh-") || rule_id.contains("helm-"),
        "azure-iac" | "azure" => rule_id.contains("azure-iac-") || rule_id.contains("iac-azure"),
        "multicloud" | "aws-gcp" => {
            rule_id.contains("aws-iac-")
                || rule_id.contains("gcp-iac-")
                || rule_id.contains("azure-iac-")
                || rule_id.contains("mesh-")
                || rule_id.contains("gitops-")
                || rule_id.contains("helm-")
        }
        "supply-chain" | "ci" => {
            rule_id.contains("/sc-")
                || rule_id.contains("/prov-")
                || rule_id.contains("/cicd-")
                || rule_id.contains("gha-")
                || rule_id.contains("dockerfile-")
                || cwe_id.eq_ignore_ascii_case("CWE-494")
                || cwe_id.eq_ignore_ascii_case("CWE-506")
                || cwe_id.eq_ignore_ascii_case("CWE-829")
        }
        "frameworks" | "backend" => rule_id.contains("/fw-"),
        "mobile-serverless" | "mobile" | "serverless" | "masvs" => {
            rule_id.contains("/mobile-")
                || rule_id.contains("/serverless-")
                || rule_id.contains("/edge-")
                || rule_id.contains("/oauth-")
                || rule_id.contains("/privacy-")
        }
        "orm-di-reflection" | "orm" | "di" | "reflection" => {
            rule_id.contains("/orm-") || rule_id.contains("/di-")
        }
        "deser-ssti-xxe" | "ssti" | "deser" | "xxe" => {
            rule_id.contains("/ssti-")
                || rule_id.contains("/deser-")
                || rule_id.contains("/xxe-")
                || rule_id.contains("deserialization")
        }
        "authz-business-logic" | "authz" | "business-logic" => {
            rule_id.contains("/authz-") || rule_id.contains("/biz-")
        }
        "sbom-vex-supply-chain" | "sbom-vex" | "vex" => {
            rule_id.contains("/sc-typosquat")
                || rule_id.contains("/sc-unverified-binary")
                || rule_id.contains("/sc-git-submodule")
                || rule_id.contains("/sc-docker-add")
                || rule_id.contains("/sc-container-secrets")
                || rule_id.contains("/sc-helm-")
                || rule_id.contains("/sc-terraform-provider")
                || rule_id.contains("/sc-npm-lifecycle")
                || rule_id.contains("/sc-cargo-build-rs")
                || rule_id.contains("/sc-vex-")
        }
        "cloud-iam-k8s-drift" | "cloud-iam" | "k8s-drift" => {
            rule_id.contains("/iam-aws-")
                || rule_id.contains("/iam-azure-")
                || rule_id.contains("/iam-gcp-")
                || rule_id.contains("/k8s-admission-")
                || rule_id.contains("/k8s-etcd-")
                || rule_id.contains("/k8s-default-serviceaccount")
                || rule_id.contains("/k8s-ingress-snippet")
                || rule_id.contains("/cloud-s3-gcs-blob-versioning")
                || rule_id.contains("/cloud-kms-key-deletion")
                || rule_id.contains("/cloud-imds-v1-hop-limit")
        }
        "api-abuse-ssrf" | "api-abuse" => {
            rule_id.contains("/api-ssrf-dns-rebinding")
                || rule_id.contains("/api-ssrf-redirect-follow")
                || rule_id.contains("/api-rate-limit-bypass")
                || rule_id.contains("/api-webhook-missing")
                || rule_id.contains("/api-file-upload-")
                || rule_id.contains("/api-zip-slip-")
                || rule_id.contains("/api-http-request-smuggling")
                || rule_id.contains("/api-xxe-svg-pdf")
                || rule_id.contains("/api-pagination-unbounded")
                || rule_id.contains("/api-cache-poisoning")
        }
        "ai-agent-runtime" | "agent-runtime" => rule_id.contains("/ai-agent-"),
        "crypto-secrets-compliance" | "crypto-compliance" => rule_id.contains("/crypto-"),
        "db-storage-security" | "db-security" => rule_id.contains("/db-"),
        "frontend-spa-mobile" | "spa-mobile" => {
            rule_id.contains("/spa-") || rule_id.contains("/mobile-")
        }
        "devsecops-iac-helm" | "iac-helm" => {
            rule_id.contains("/iac-tf-")
                || rule_id.contains("/iac-k8s-")
                || rule_id.contains("/iac-docker-compose")
                || rule_id.contains("/iac-azure-kv")
                || rule_id.contains("/iac-azure-aks")
                || rule_id.contains("/iac-github-actions-artifact")
                || rule_id.contains("/iac-helm-secret")
        }
        "exploit-chain-resilience" | "exploit-chain" => rule_id.contains("/chain-"),
        "secrets" | "secret" => {
            rule_id.contains("secret")
                || rule_id.contains("token-literal")
                || rule_id.contains("private-key")
                || rule_id.contains("signing-key")
                || rule_id.contains("acme-dns-token")
                || rule_id.contains("build-arg")
                || rule_id.contains("credential-in-tool-trace")
                || rule_id.contains("hardcoded-creds")
                || cwe_id.eq_ignore_ascii_case("CWE-798")
        }
        _ => true,
    }
}

/// Returns the canonical list of 50 supported CLI/Console rule packs.
#[must_use]
pub fn supported_rule_packs() -> &'static [&'static str] {
    &[
        "all",
        "cwe-top25",
        "owasp",
        "owasp-api",
        "ai-llm",
        "crypto",
        "iac",
        "k8s",
        "azure-iac",
        "multicloud",
        "supply-chain",
        "frameworks",
        "mobile-serverless",
        "pqc",
        "agentic-mcp",
        "privacy-compliance",
        "distributed",
        "mlops-data",
        "embedded-ot",
        "smart-contract",
        "browser-client",
        "identity-iam",
        "observability-audit",
        "runtime-kernel",
        "policy-vault-db",
        "mitre-attack",
        "provenance-signing",
        "network-gateway",
        "finops-safety",
        "multitenant-saas",
        "cicd-top10",
        "memory-concurrency",
        "genai-rag-atlas",
        "realtime-rpc",
        "zerotrust-mesh",
        "pki-kms-hsm",
        "tool-isolation",
        "orm-di-reflection",
        "deser-ssti-xxe",
        "authz-business-logic",
        "sbom-vex-supply-chain",
        "cloud-iam-k8s-drift",
        "api-abuse-ssrf",
        "ai-agent-runtime",
        "crypto-secrets-compliance",
        "db-storage-security",
        "frontend-spa-mobile",
        "devsecops-iac-helm",
        "exploit-chain-resilience",
        "secrets",
    ]
}

/// Looks up compliance metadata (OWASP Top 10, CWE Top 25 rank, Auto-Fix guidance) by CWE ID.
#[must_use]
pub fn lookup_cwe_meta(cwe_id: &str) -> Option<&'static CweComplianceMeta> {
    let norm = cwe_id.trim().to_ascii_uppercase();
    CWE_COMPLIANCE_CATALOG
        .iter()
        .find(|m| m.cwe_id.eq_ignore_ascii_case(&norm))
}

/// Parses an audited inline suppression comment (`fdai-ignore: <rule-id|*> reason=<justification>`).
/// Fail-Closed: suppressions WITHOUT an explicit non-empty `reason=` (minimum 6 chars) are REJECTED
/// so engineers cannot silently hide security findings without an audit trail.
#[must_use]
pub fn parse_audited_inline_suppression(line_text: &str, line_num: u32) -> Option<InlineSuppressionDirective> {
    let lower = line_text.to_ascii_lowercase();
    let idx = lower.find("fdai-ignore:")?;
    let rest = line_text[idx + "fdai-ignore:".len()..].trim();
    let rest_low = rest.to_ascii_lowercase();
    let reason_pos = rest_low.find("reason=")?;
    let rule_id = rest[..reason_pos].trim().trim_end_matches([',', ';']).trim();
    let reason = rest[reason_pos + "reason=".len()..]
        .trim()
        .trim_end_matches("*/")
        .trim_end_matches("-->")
        .trim()
        .trim_matches(['"', '\''])
        .trim();
    if rule_id.is_empty() || reason.len() < 6 {
        return None;
    }
    Some(InlineSuppressionDirective {
        rule_id: rule_id.to_owned(),
        reason: reason.to_owned(),
        line: line_num,
    })
}

/// Checks whether a finding on `(rule_id, line)` matches an audited suppression directive
/// on the same line or immediately preceding line (`line - 1`).
#[must_use]
pub fn find_matching_suppression<'a>(
    directives: &'a [InlineSuppressionDirective],
    rule_id: &str,
    finding_line: u32,
) -> Option<&'a InlineSuppressionDirective> {
    directives.iter().find(|d| {
        (d.line == finding_line || d.line.saturating_add(1) == finding_line)
            && (d.rule_id == "*" || d.rule_id.eq_ignore_ascii_case(rule_id))
    })
}
