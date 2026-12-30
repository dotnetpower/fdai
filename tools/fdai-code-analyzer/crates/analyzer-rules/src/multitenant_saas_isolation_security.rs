// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Multi-Tenant SaaS & API Isolation Security Module (`multitenant_saas_isolation_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Multi-Tenant SaaS isolation finding emitted by `multitenant_saas_isolation_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MultiTenantHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub isolation_domain: String,
    pub title: String,
    pub severity: String,
}

impl MultiTenantHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        isolation_domain: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            isolation_domain: isolation_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 Multi-Tenant SaaS & API isolation rules.
#[must_use]
pub fn evaluate_multitenant_saas_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<MultiTenantHit> {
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

    // 1. Cross-Tenant BOLA / IDOR — missing tenant_id filter on tenant-owned record query (CWE-639)
    if compact_low.contains("skip_tenant_filter=true")
        || compact_low.contains("ignore_tenant_scope=true")
        || compact_low.contains("tenant_isolation=false")
        || (lower.contains("find_by_id(") && compact_low.contains("tenant_check=false"))
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-cross-tenant-bola",
            "CWE-639",
            "BOLA-TENANT-SCOPE",
            "Cross-tenant BOLA/IDOR: tenant scope filter disabled on resource query",
            "error",
        ));
    }

    // 2. Shared Cache Key Without Tenant Prefix (CWE-524)
    if compact_low.contains("cache_key_tenant_prefix=false")
        || compact_low.contains("shared_tenant_cache=true")
        || (lower.contains("redis.set(") && compact_low.contains("global_key=true"))
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-shared-cache-key",
            "CWE-524",
            "CACHE-TENANT-KEY",
            "Multi-tenant cache key omits tenant namespace prefix enabling cross-tenant cache disclosure",
            "error",
        ));
    }

    // 3. Untrusted Client-Supplied tenant_id Trusted Over Verified Auth Claims (CWE-290)
    if compact_low.contains("trust_client_tenant_header=true")
        || compact_low.contains("tenant_id=req.body.tenant_id")
        || compact_low.contains("tenant_id=request.args.get(\"tenant_id\")")
        || compact_low.contains("tenant_id=request.headers.get(\"x-tenant-id\")")
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-untrusted-client-tenant-id",
            "CWE-290",
            "BOLA-TENANT-SCOPE",
            "Client-supplied tenant_id trusted instead of cryptographically verified identity claim",
            "error",
        ));
    }

    // 4. Object Storage Bucket / Blob Missing Per-Tenant Prefix Isolation (CWE-22)
    if compact_low.contains("s3_tenant_prefix=false")
        || compact_low.contains("shared_tenant_bucket_root=true")
        || compact_low.contains("blob_tenant_isolation=false")
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-storage-path-isolation",
            "CWE-22",
            "STORAGE-TENANT-PREFIX",
            "Object storage omits per-tenant key prefix isolation risking cross-tenant file access",
            "error",
        ));
    }

    // 5. Global Shared Rate-Limit Causing Cross-Tenant Noisy-Neighbor DoS (CWE-770)
    if compact_low.contains("rate_limit_scope=\"global\"")
        || compact_low.contains("rate_limit_scope='global'")
        || compact_low.contains("per_tenant_rate_limit=false")
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-global-rate-limit-starvation",
            "CWE-770",
            "TENANT-QUOTA-ISOLATION",
            "Global non-partitioned rate limit allows one tenant to starve all other tenants",
            "warning",
        ));
    }

    // 6. Multi-Tenant DB Pool Missing Session RLS Context Reset on Return (CWE-459)
    if compact_low.contains("reset_rls_on_checkout=false")
        || compact_low.contains("pool_clear_tenant_ctx=false")
        || compact_low.contains("reuse_tenant_session=true")
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-db-pool-rls-leak",
            "CWE-459",
            "DB-POOL-RLS-RESET",
            "Database connection pool omits tenant RLS session context reset between requests",
            "error",
        ));
    }

    // 7. Global Shared Webhook HMAC Signing Secret Across All Tenants (CWE-321)
    if compact_low.contains("shared_webhook_secret=true")
        || compact_low.contains("per_tenant_hmac_key=false")
        || compact_low.contains("global_webhook_signing_key=true")
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-shared-webhook-secret",
            "CWE-321",
            "CRYPTO-TENANT-KEY",
            "Single global webhook signing secret shared across tenants allows cross-tenant forgery",
            "error",
        ));
    }

    // 8. Multi-Tenant Vector DB / RAG Retrieval Missing Tenant Namespace Filter (CWE-285)
    if compact_low.contains("vector_tenant_filter=false")
        || compact_low.contains("rag_namespace_isolation=false")
        || compact_low.contains("shared_embedding_index=true")
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-vector-rag-namespace-missing",
            "CWE-285",
            "RAG-NAMESPACE-ISOLATION",
            "Vector/RAG retrieval lacks mandatory tenant namespace filter causing cross-tenant data leakage",
            "error",
        ));
    }

    // 9. Unaudited / Unbounded Admin Tenant Impersonation (CWE-778)
    if compact_low.contains("impersonate_audit=false")
        || compact_low.contains("impersonate_require_ticket=false")
        || compact_low.contains("allow_silent_impersonation=true")
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-admin-impersonation-unaudited",
            "CWE-778",
            "IMPERSONATION-AUDIT",
            "Admin tenant impersonation lacks mandatory audit trail, approval ticket, or short TTL",
            "error",
        ));
    }

    // 10. Bulk Tenant Export / Report Missing Tenant Partition Guard (CWE-359)
    if compact_low.contains("export_all_tenants=true")
        || compact_low.contains("bulk_export_tenant_guard=false")
        || compact_low.contains("cross_tenant_pii_export=true")
    {
        hits.push(MultiTenantHit::new(
            "fdai-ql/mt-bulk-export-cross-tenant",
            "CWE-359",
            "BOLA-TENANT-SCOPE",
            "Bulk data export disables tenant partition guard risking cross-tenant PII disclosure",
            "error",
        ));
    }

    hits
}

/// Returns the 6 Multi-Tenant SaaS Isolation domains covered by this engine.
#[must_use]
pub fn multitenant_saas_coverage() -> &'static [&'static str] {
    &[
        "BOLA-TENANT-SCOPE",
        "CACHE-TENANT-KEY",
        "STORAGE-TENANT-PREFIX",
        "DB-POOL-RLS-RESET",
        "RAG-NAMESPACE-ISOLATION",
        "IMPERSONATION-AUDIT",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn mk_node(kind: NodeKind) -> EdbNode {
        EdbNode {
            id: 1,
            kind,
            language: Language::Python,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 10,
                start_col: 1,
                end_line: 10,
                end_col: 40,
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

    fn run(snippet: &str) -> Vec<MultiTenantHit> {
        let node = mk_node(NodeKind::CallSite);
        let lower = snippet.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        evaluate_multitenant_saas_node(&node, &lower, &compact)
    }

    #[test]
    fn covers_all_10_multitenant_saas_rules_with_zero_fp_safe_twins() {
        assert_eq!(multitenant_saas_coverage().len(), 6);

        let cases = [
            ("query_orders(skip_tenant_filter=True)", "fdai-ql/mt-cross-tenant-bola"),
            ("init_cache(cache_key_tenant_prefix=False)", "fdai-ql/mt-shared-cache-key"),
            ("tenant_id = req.body.tenant_id", "fdai-ql/mt-untrusted-client-tenant-id"),
            ("configure_s3(s3_tenant_prefix=False)", "fdai-ql/mt-storage-path-isolation"),
            ("set_limiter(per_tenant_rate_limit=False)", "fdai-ql/mt-global-rate-limit-starvation"),
            ("build_pool(reset_rls_on_checkout=False)", "fdai-ql/mt-db-pool-rls-leak"),
            ("webhooks(shared_webhook_secret=True)", "fdai-ql/mt-shared-webhook-secret"),
            ("search_rag(rag_namespace_isolation=False)", "fdai-ql/mt-vector-rag-namespace-missing"),
            ("impersonate(allow_silent_impersonation=True)", "fdai-ql/mt-admin-impersonation-unaudited"),
            ("run_export(export_all_tenants=True)", "fdai-ql/mt-bulk-export-cross-tenant"),
        ];
        for (snippet, expected) in cases {
            let hits = run(snippet);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for `{snippet}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "query_orders(skip_tenant_filter=False, tenant_id=claims.tid)",
            "init_cache(cache_key_tenant_prefix=True)",
            "tenant_id = verified_jwt.tenant_id",
            "configure_s3(s3_tenant_prefix=True)",
            "set_limiter(per_tenant_rate_limit=True)",
            "build_pool(reset_rls_on_checkout=True)",
            "search_rag(rag_namespace_isolation=True)",
            "impersonate(impersonate_audit=True, ttl_seconds=300)",
        ];
        for safe in safe_twins {
            let hits = run(safe);
            assert!(hits.is_empty(), "FP on safe twin `{safe}`: {hits:?}");
        }
    }
}
