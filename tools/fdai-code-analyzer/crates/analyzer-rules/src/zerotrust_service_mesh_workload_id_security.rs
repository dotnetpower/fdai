// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! NIST SP 800-207 Zero-Trust Service Mesh, SPIFFE/SPIRE, Envoy, Cilium & Workload Identity Security Module (`zerotrust_service_mesh_workload_id_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Zero-Trust Service Mesh or Workload Identity finding emitted by `zerotrust_service_mesh_workload_id_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZeroTrustMeshHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub zerotrust_pillar: String,
    pub title: String,
    pub severity: String,
}

impl ZeroTrustMeshHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        zerotrust_pillar: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            zerotrust_pillar: zerotrust_pillar.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 NIST SP 800-207 Zero-Trust Service Mesh & Workload Identity rules.
#[must_use]
pub fn evaluate_zerotrust_mesh_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<ZeroTrustMeshHit> {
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
            | NodeKind::WorkflowStep
    ) {
        return hits;
    }

    // 1. Service Mesh mTLS Downgraded to PERMISSIVE or DISABLE (CWE-319)
    if compact_low.contains("mtls_mode=\"permissive\"")
        || compact_low.contains("mtls_mode='permissive'")
        || compact_low.contains("mtls_mode=\"disable\"")
        || compact_low.contains("peer_auth_mtls=false")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-mesh-mtls-permissive",
            "CWE-319",
            "ZT-STRICT-MTLS",
            "Service mesh PeerAuthentication downgrades mTLS to PERMISSIVE or DISABLE",
            "error",
        ));
    }

    // 2. SPIFFE/SPIRE Wildcard Trust Domain or Any-Workload Acceptance (CWE-290)
    if lower.contains("spiffe://*")
        || compact_low.contains("allow_any_spiffe_id=true")
        || compact_low.contains("spiffe_trust_domain=\"*\"")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-spiffe-wildcard-trust",
            "CWE-290",
            "ZT-SPIFFE-IDENTITY",
            "SPIFFE/SPIRE workload policy allows wildcard trust domain or any SVID identity",
            "error",
        ));
    }

    // 3. Cilium / Kubernetes NetworkPolicy Unrestricted Egress (CWE-284)
    if compact_low.contains("network_policy_egress_any=true")
        || compact_low.contains("cilium_allow_all_egress=true")
        || compact_low.contains("egress_cidr=\"0.0.0.0/0\"")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-netpol-unrestricted-egress",
            "CWE-284",
            "ZT-MICROSEGMENTATION",
            "Zero-Trust NetworkPolicy permits unrestricted 0.0.0.0/0 egress enabling exfiltration",
            "error",
        ));
    }

    // 4. Envoy RBAC Shadow-Only / Enforcement Disabled (CWE-862)
    if compact_low.contains("envoy_rbac_shadow_only=true")
        || compact_low.contains("rbac_enforce=false")
        || compact_low.contains("mesh_authz_dry_run_only=true")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-envoy-rbac-shadow-only",
            "CWE-862",
            "ZT-POLICY-ENFORCEMENT",
            "Envoy/Mesh RBAC authorization filter runs in shadow-only mode without enforcing denials",
            "error",
        ));
    }

    // 5. Kubernetes Host Namespace Escape (`hostNetwork`/`hostPID`/`hostIPC: true`) (CWE-250)
    if compact_low.contains("hostnetwork:true")
        || compact_low.contains("hostpid:true")
        || compact_low.contains("hostipc:true")
        || compact_low.contains("host_network=true")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-k8s-host-namespace-share",
            "CWE-250",
            "ZT-WORKLOAD-ISOLATION",
            "Kubernetes workload shares host network, PID, or IPC namespace breaking pod isolation",
            "error",
        ));
    }

    // 6. Azure Workload Identity / AWS IRSA Wildcard ServiceAccount Federation (CWE-269)
    if compact_low.contains("trust_all_service_accounts=true")
        || compact_low.contains("federated_subject=\"system:serviceaccount:*:*\"")
        || compact_low.contains("irsa_sub_wildcard=true")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-workload-id-wildcard-sa",
            "CWE-269",
            "ZT-WORKLOAD-IDENTITY",
            "Cloud Workload Identity/IRSA federation accepts wildcard Kubernetes ServiceAccount subject",
            "error",
        ));
    }

    // 7. Service Mesh JWT Verification Bypassed (`jwt_verify_disabled=true`) (CWE-347)
    if compact_low.contains("mesh_jwt_verify=false")
        || compact_low.contains("skip_jwks_signature=true")
        || compact_low.contains("trust_forwarded_jwt_unverified=true")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-mesh-jwt-verify-disabled",
            "CWE-347",
            "ZT-TOKEN-VERIFICATION",
            "Service mesh forwards or trusts JWT claims without cryptographic JWKS signature verification",
            "error",
        ));
    }

    // 8. Gateway / Ingress Backend TLS Verification Disabled (CWE-295)
    if compact_low.contains("backend_tls_verify=false")
        || compact_low.contains("upstream_insecure_skip_verify=true")
        || compact_low.contains("gateway_skip_backend_ca=true")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-gateway-backend-tls-skip",
            "CWE-295",
            "ZT-STRICT-MTLS",
            "Ingress/Gateway disables TLS certificate verification to upstream backend services",
            "error",
        ));
    }

    // 9. East-West Plaintext Internal Service Traffic Allowed (CWE-319)
    if compact_low.contains("allow_plaintext_east_west=true")
        || compact_low.contains("internal_tls_disabled=true")
        || compact_low.contains("mesh_plaintext_fallback=true")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-east-west-plaintext",
            "CWE-319",
            "ZT-STRICT-MTLS",
            "East-West internal cluster traffic permits plaintext HTTP/gRPC fallback violating Zero-Trust",
            "error",
        ));
    }

    // 10. Implicit Trust by Internal CIDR / Private IP Without Workload Identity (CWE-290)
    if compact_low.contains("trust_rfc1918_without_auth=true")
        || compact_low.contains("skip_auth_for_internal_ip=true")
        || compact_low.contains("implicit_vpc_trust=true")
    {
        hits.push(ZeroTrustMeshHit::new(
            "fdai-ql/zt-implicit-network-cidr-trust",
            "CWE-290",
            "ZT-NEVER-TRUST-ALWAYS-VERIFY",
            "Service grants implicit authentication based solely on private CIDR/IP bypassing identity",
            "error",
        ));
    }

    hits
}

/// Returns the 6 NIST SP 800-207 Zero-Trust Service Mesh pillars covered by this engine.
#[must_use]
pub fn zerotrust_mesh_coverage() -> &'static [&'static str] {
    &[
        "ZT-STRICT-MTLS",
        "ZT-SPIFFE-IDENTITY",
        "ZT-MICROSEGMENTATION",
        "ZT-POLICY-ENFORCEMENT",
        "ZT-WORKLOAD-IDENTITY",
        "ZT-NEVER-TRUST-ALWAYS-VERIFY",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn mk_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::IacResource,
            language: Language::Python,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 12,
                start_col: 1,
                end_line: 12,
                end_col: 50,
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

    fn run(snippet: &str) -> Vec<ZeroTrustMeshHit> {
        let node = mk_node();
        let lower = snippet.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        evaluate_zerotrust_mesh_node(&node, &lower, &compact)
    }

    #[test]
    fn covers_all_10_zerotrust_mesh_rules_with_zero_fp_safe_twins() {
        assert_eq!(zerotrust_mesh_coverage().len(), 6);

        let cases = [
            ("istio(mtls_mode='PERMISSIVE')", "fdai-ql/zt-mesh-mtls-permissive"),
            ("svid = 'spiffe://*'", "fdai-ql/zt-spiffe-wildcard-trust"),
            ("netpol(cilium_allow_all_egress=True)", "fdai-ql/zt-netpol-unrestricted-egress"),
            ("envoy(envoy_rbac_shadow_only=True)", "fdai-ql/zt-envoy-rbac-shadow-only"),
            ("pod_spec(hostNetwork: true)", "fdai-ql/zt-k8s-host-namespace-share"),
            ("workload_id(trust_all_service_accounts=True)", "fdai-ql/zt-workload-id-wildcard-sa"),
            ("mesh(mesh_jwt_verify=False)", "fdai-ql/zt-mesh-jwt-verify-disabled"),
            ("gateway(backend_tls_verify=False)", "fdai-ql/zt-gateway-backend-tls-skip"),
            ("cluster(allow_plaintext_east_west=True)", "fdai-ql/zt-east-west-plaintext"),
            ("auth(skip_auth_for_internal_ip=True)", "fdai-ql/zt-implicit-network-cidr-trust"),
        ];
        for (snippet, expected) in cases {
            let hits = run(snippet);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for `{snippet}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "istio(mtls_mode='STRICT')",
            "svid = 'spiffe://prod.example.com/ns/core/sa/api'",
            "pod_spec(hostNetwork: false, hostPID: false)",
            "gateway(backend_tls_verify=True)",
            "auth(skip_auth_for_internal_ip=False)",
        ];
        for safe in safe_twins {
            let hits = run(safe);
            assert!(hits.is_empty(), "FP on safe twin `{safe}`: {hits:?}");
        }
    }
}
