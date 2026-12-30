// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Modern GraphQL, gRPC, WebSocket, SSE, Protobuf & tRPC Realtime API Security Module (`graphql_grpc_realtime_api_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single GraphQL/gRPC/WebSocket/SSE/RPC finding emitted by `graphql_grpc_realtime_api_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RealtimeApiHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub protocol_domain: String,
    pub title: String,
    pub severity: String,
}

impl RealtimeApiHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        protocol_domain: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            protocol_domain: protocol_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 GraphQL, gRPC, WebSocket, SSE, Protobuf & tRPC API security rules.
#[must_use]
pub fn evaluate_realtime_api_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<RealtimeApiHit> {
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

    // 1. GraphQL Batching / Aliasing Amplification DoS (CWE-400)
    if compact_low.contains("allow_batch_queries=true")
        || compact_low.contains("max_aliases=0")
        || compact_low.contains("graphql_batch_limit=none")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-graphql-batching-dos",
            "CWE-400",
            "GRAPHQL-DOS",
            "GraphQL batching or alias limit disabled allowing single-request query amplification DoS",
            "error",
        ));
    }

    // 2. GraphQL Introspection / Playground Exposed in Production (CWE-200)
    if compact_low.contains("graphql_introspection_prod=true")
        || compact_low.contains("graphiql_enabled=true")
        || compact_low.contains("playground_in_prod=true")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-graphql-introspection-prod",
            "CWE-200",
            "GRAPHQL-SCHEMA-EXPOSURE",
            "GraphQL introspection or interactive playground exposed in production environment",
            "warning",
        ));
    }

    // 3. Unauthenticated GraphQL Subscription Stream (CWE-306)
    if compact_low.contains("subscription_auth=false")
        || compact_low.contains("graphql_ws_skip_auth=true")
        || compact_low.contains("allow_anon_subscriptions=true")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-graphql-subscription-noauth",
            "CWE-306",
            "GRAPHQL-AUTH",
            "GraphQL WebSocket subscription omits authentication during connection handshake",
            "error",
        ));
    }

    // 4. gRPC Server Reflection Enabled in Production (CWE-200)
    if compact_low.contains("grpc_reflection_prod=true")
        || compact_low.contains("enable_grpc_reflection=true")
        || (lower.contains("reflection::register") && compact_low.contains("prod=true"))
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-grpc-reflection-exposed",
            "CWE-200",
            "GRPC-RECON",
            "gRPC server reflection enabled in production exposing internal service descriptors",
            "warning",
        ));
    }

    // 5. gRPC Plaintext / Insecure Channel Transport (CWE-319)
    if lower.contains("grpc.insecure_channel(")
        || lower.contains("grpc.withinsecure(")
        || compact_low.contains("grpc_plaintext_channel=true")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-grpc-plaintext-channel",
            "CWE-319",
            "GRPC-TLS",
            "gRPC client/server configured with plaintext insecure channel without TLS/mTLS",
            "error",
        ));
    }

    // 6. Cross-Site WebSocket Hijacking (CSWSH) — Missing Origin Verification (CWE-346)
    if compact_low.contains("ws_check_origin=false")
        || compact_low.contains("websocket_allow_any_origin=true")
        || compact_low.contains("skip_ws_origin_check=true")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-websocket-cswsh-origin",
            "CWE-346",
            "WEBSOCKET-CSWSH",
            "WebSocket upgrade omits Origin header validation enabling Cross-Site WebSocket Hijacking",
            "error",
        ));
    }

    // 7. WebSocket Unbounded Frame / Message Size OOM (CWE-770)
    if compact_low.contains("ws_max_message_size=0")
        || compact_low.contains("max_frame_size=none")
        || compact_low.contains("websocket_unbounded_frame=true")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-websocket-unbounded-frame",
            "CWE-770",
            "WEBSOCKET-DOS",
            "WebSocket server omits maximum frame/message size cap enabling memory exhaustion DoS",
            "warning",
        ));
    }

    // 8. Unauthenticated Server-Sent Events (SSE) Stream (CWE-306)
    if compact_low.contains("sse_require_auth=false")
        || compact_low.contains("public_sse_tenant_stream=true")
        || compact_low.contains("event_source_skip_auth=true")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-sse-unauthenticated-stream",
            "CWE-306",
            "SSE-AUTH",
            "Server-Sent Events stream exposes live operational/tenant events without authentication",
            "error",
        ));
    }

    // 9. Protobuf / JSON Deserializer Allowing Unknown Fields into Privileged Bind (CWE-915)
    if compact_low.contains("proto_allow_unknown_mass_bind=true")
        || compact_low.contains("discard_unknown_fields=false")
        || compact_low.contains("rpc_strict_schema_fields=false")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-protobuf-unknown-field-bind",
            "CWE-915",
            "PROTOBUF-SCHEMA",
            "RPC/Protobuf deserializer permits unknown/extra fields into privileged model binding",
            "warning",
        ));
    }

    // 10. tRPC / JSON-RPC Unbounded Batch Request Amplification (CWE-400)
    if compact_low.contains("trpc_batch_limit=0")
        || compact_low.contains("jsonrpc_max_batch=none")
        || compact_low.contains("rpc_batch_unbounded=true")
    {
        hits.push(RealtimeApiHit::new(
            "fdai-ql/rpc-trpc-unbounded-batch",
            "CWE-400",
            "RPC-BATCH-DOS",
            "tRPC/JSON-RPC batching has no maximum request count enabling CPU/DB amplification DoS",
            "warning",
        ));
    }

    hits
}

/// Returns the 6 Realtime API security domains covered by this engine.
#[must_use]
pub fn realtime_api_coverage() -> &'static [&'static str] {
    &[
        "GRAPHQL-DOS",
        "GRAPHQL-AUTH",
        "GRPC-TLS",
        "WEBSOCKET-CSWSH",
        "SSE-AUTH",
        "PROTOBUF-SCHEMA",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn mk_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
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

    fn run(snippet: &str) -> Vec<RealtimeApiHit> {
        let node = mk_node();
        let lower = snippet.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        evaluate_realtime_api_node(&node, &lower, &compact)
    }

    #[test]
    fn covers_all_10_realtime_api_rules_with_zero_fp_safe_twins() {
        assert_eq!(realtime_api_coverage().len(), 6);

        let cases = [
            ("gql_server(allow_batch_queries=True)", "fdai-ql/rpc-graphql-batching-dos"),
            ("gql_cfg(graphql_introspection_prod=True)", "fdai-ql/rpc-graphql-introspection-prod"),
            ("gql_ws(subscription_auth=False)", "fdai-ql/rpc-graphql-subscription-noauth"),
            ("grpc_cfg(grpc_reflection_prod=True)", "fdai-ql/rpc-grpc-reflection-exposed"),
            ("ch = grpc.insecure_channel('api.internal:50051')", "fdai-ql/rpc-grpc-plaintext-channel"),
            ("ws_upgrade(ws_check_origin=False)", "fdai-ql/rpc-websocket-cswsh-origin"),
            ("ws_cfg(ws_max_message_size=0)", "fdai-ql/rpc-websocket-unbounded-frame"),
            ("sse_route(sse_require_auth=False)", "fdai-ql/rpc-sse-unauthenticated-stream"),
            ("proto_parse(discard_unknown_fields=False)", "fdai-ql/rpc-protobuf-unknown-field-bind"),
            ("trpc_router(trpc_batch_limit=0)", "fdai-ql/rpc-trpc-unbounded-batch"),
        ];
        for (snippet, expected) in cases {
            let hits = run(snippet);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for `{snippet}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "gql_server(allow_batch_queries=False, max_aliases=5)",
            "ch = grpc.secure_channel('api.internal:50051', creds)",
            "ws_upgrade(ws_check_origin=True, ws_max_message_size=65536)",
            "sse_route(sse_require_auth=True)",
            "trpc_router(trpc_batch_limit=10)",
        ];
        for safe in safe_twins {
            let hits = run(safe);
            assert!(hits.is_empty(), "FP on safe twin `{safe}`: {hits:?}");
        }
    }
}
