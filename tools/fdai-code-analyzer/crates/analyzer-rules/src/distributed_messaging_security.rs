// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Distributed Systems, Event-Bus, Message Broker & Resilience Security Module (`distributed_messaging_security`).
//! Covers Kafka, RabbitMQ, NATS, Redis, Webhook Redirect SSRF, Retry Storms, Circuit Breakers, Replay, Subgraph & Cache Poisoning.
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single distributed systems, messaging broker, or resilience security finding emitted by `distributed_messaging_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DistributedMessagingHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub messaging_domain: String,
    pub title: String,
    pub severity: String,
}

impl DistributedMessagingHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        messaging_domain: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            messaging_domain: messaging_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 distributed event-bus, broker, SSRF redirect, retry, replay & cache poisoning rules.
#[must_use]
pub fn evaluate_distributed_messaging_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<DistributedMessagingHit> {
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

    // 1. Kafka PLAINTEXT Broker or Disabled SSL Hostname Verification (CWE-319)
    if compact_low.contains("security.protocol=plaintext")
        || compact_low.contains("security_protocol=\"plaintext\"")
        || compact_low.contains("security_protocol='plaintext'")
        || compact_low.contains("ssl.endpoint.identification.algorithm=\"\"")
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-kafka-plaintext-no-sasl",
            "CWE-319",
            "Kafka-EventBus",
            "Kafka client/broker uses PLAINTEXT or disables SSL hostname verification; enforce SASL_SSL",
            "error",
        ));
    }

    // 2. RabbitMQ Default guest:guest or Cleartext AMQP on Remote Host (CWE-798 / CWE-319)
    if lower.contains("amqp://guest:guest@")
        || (lower.contains("amqp://")
            && !lower.contains("amqps://")
            && !lower.contains("localhost")
            && !lower.contains("127.0.0.1"))
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-rabbitmq-insecure-amqp",
            "CWE-798",
            "RabbitMQ-Broker",
            "RabbitMQ uses default guest:guest credentials or cleartext amqp:// on non-local host; use amqps://",
            "error",
        ));
    }

    // 3. NATS Unauthenticated / Cleartext Remote Bus Connection (CWE-306)
    if (lower.contains("nats://")
        && !lower.contains("tls://")
        && !lower.contains("localhost")
        && !lower.contains("127.0.0.1")
        && !lower.contains("creds"))
        || compact_low.contains("allow_anonymous_nats=true")
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-nats-no-auth-tls",
            "CWE-306",
            "NATS-EventBus",
            "NATS event-bus connects over cleartext nats:// without TLS/NKey/JWT credentials",
            "error",
        ));
    }

    // 4. Redis Cleartext Connection or Disabled Protected Mode (CWE-319)
    if (lower.contains("redis://")
        && !lower.contains("rediss://")
        && !lower.contains("localhost")
        && !lower.contains("127.0.0.1"))
        || lower.contains("protected-mode no")
        || compact_low.contains("requirepass\"\"")
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-redis-no-tls-no-acl",
            "CWE-319",
            "Redis-Cache",
            "Redis uses cleartext redis:// on remote host or disables protected-mode/ACL auth; use rediss://",
            "error",
        ));
    }

    // 5. Outbound Event Webhook Following Redirects (SSRF / DNS Rebinding Bypass, CWE-918)
    if (lower.contains("webhook") || lower.contains("dispatch_event"))
        && (compact_low.contains("allow_redirects=true")
            || compact_low.contains("follow_redirects=true")
            || compact_low.contains("followredirects:true"))
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-webhook-ssrf-redirect",
            "CWE-918",
            "Event-Webhook",
            "Outbound webhook dispatcher enables HTTP redirects enabling SSRF redirect-to-IMDS bypass",
            "error",
        ));
    }

    // 6. Unbounded Retry Storm / Zero Backoff Thundering Herd (CWE-400)
    if compact_low.contains("retry_forever=true")
        || compact_low.contains("max_retries=none")
        || (compact_low.contains("backoff=0") && compact_low.contains("jitter=false"))
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-unbounded-retry-storm",
            "CWE-400",
            "Resilience-Retry",
            "Distributed client configures unbounded retries or zero-backoff without jitter (retry storm DoS)",
            "warning",
        ));
    }

    // 7. Disabled Circuit Breaker / Fail-Open Authorization or Downstream Guard (CWE-755)
    if compact_low.contains("circuit_breaker=false")
        || compact_low.contains("fail_open=true")
        || compact_low.contains("fail_open:true")
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-fail-open-or-no-breaker",
            "CWE-755",
            "Resilience-Safety",
            "Service client disables circuit breaker or configures fail_open=true violating fail-closed safety",
            "error",
        ));
    }

    // 8. Event Consumer Disabling Replay / Idempotency Deduplication (CWE-294)
    if compact_low.contains("skip_replay_check=true")
        || compact_low.contains("allow_duplicate_events=true")
        || compact_low.contains("dedup_window=0")
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-event-replay-no-dedup",
            "CWE-294",
            "Event-Idempotency",
            "Event consumer disables replay protection or deduplication window (event replay attack)",
            "error",
        ));
    }

    // 9. Trusting Spoofable Forwarded Headers on Unauthenticated Internal Subgraph (CWE-306)
    if compact_low.contains("trust_forwarded_headers=true")
        || compact_low.contains("trustproxy:true")
        || compact_low.contains("trust_proxy=true")
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-unverified-forwarded-headers",
            "CWE-306",
            "ZeroTrust-Gateway",
            "Service blindly trusts X-Forwarded-* headers from all peers without trusted proxy CIDR / mTLS",
            "warning",
        ));
    }

    // 10. Web Cache Poisoning via Unkeyed Host / Ignored Vary Header (CWE-444)
    if compact_low.contains("ignore_vary=true")
        || compact_low.contains("cache_unkeyed_host=true")
        || compact_low.contains("ignorevary:true")
    {
        hits.push(DistributedMessagingHit::new(
            "fdai-ql/dist-cache-poisoning-unkeyed-header",
            "CWE-444",
            "Edge-Cache",
            "Cache layer ignores Vary or omits forwarded host header from cache key (web cache poisoning)",
            "error",
        ));
    }

    hits
}

/// Returns the distributed systems & messaging resilience domains covered by FDAI.
#[must_use]
pub fn distributed_resilience_coverage() -> &'static [&'static str] {
    &[
        "KAFKA-SASL-SSL",
        "RABBITMQ-AMQPS",
        "NATS-TLS-NKEY",
        "REDIS-TLS-ACL",
        "WEBHOOK-SSRF-PIN",
        "CIRCUIT-BREAKER-FAIL-CLOSED",
        "EVENT-REPLAY-DEDUP",
        "CACHE-KEY-INTEGRITY",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn dm_node() -> EdbNode {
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
    fn covers_all_10_distributed_messaging_resilience_rules_with_zero_fp_safe_twins() {
        assert_eq!(distributed_resilience_coverage().len(), 8);
        let cases = [
            ("KafkaProducer(security_protocol='PLAINTEXT')", "fdai-ql/dist-kafka-plaintext-no-sasl"),
            ("connect('amqp://guest:guest@broker.prod:5672/')", "fdai-ql/dist-rabbitmq-insecure-amqp"),
            ("nats.connect('nats://bus.prod.internal:4222')", "fdai-ql/dist-nats-no-auth-tls"),
            ("redis.from_url('redis://cache.prod.internal:6379')", "fdai-ql/dist-redis-no-tls-no-acl"),
            ("dispatch_webhook(url, allow_redirects=True)", "fdai-ql/dist-webhook-ssrf-redirect"),
            ("RetryPolicy(retry_forever=True)", "fdai-ql/dist-unbounded-retry-storm"),
            ("PolicyGate(fail_open=True)", "fdai-ql/dist-fail-open-or-no-breaker"),
            ("EventConsumer(skip_replay_check=True)", "fdai-ql/dist-event-replay-no-dedup"),
            ("app.set(trust_forwarded_headers=True)", "fdai-ql/dist-unverified-forwarded-headers"),
            ("CacheLayer(ignore_vary=True)", "fdai-ql/dist-cache-poisoning-unkeyed-header"),
        ];
        for (code, expected) in cases {
            let n = dm_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_distributed_messaging_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            "KafkaProducer(security_protocol='SASL_SSL')",
            "connect('amqps://svc:tok@broker.prod:5671/')",
            "redis.from_url('rediss://cache.prod.internal:6380')",
            "dispatch_webhook(url, allow_redirects=False)",
            "PolicyGate(fail_open=False)",
            "redis.from_url('redis://127.0.0.1:6379')",
        ];
        for safe in safe_twins {
            let n = dm_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_distributed_messaging_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

