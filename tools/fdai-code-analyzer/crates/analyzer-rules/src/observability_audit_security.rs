// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Observability, SIEM, Audit-Trail Integrity & Anti-Tampering Security Module (`observability_audit_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Observability / SIEM / Audit-Trail Integrity finding emitted by `observability_audit_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObservabilityAuditHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub telemetry_domain: String,
    pub title: String,
    pub severity: String,
    pub requires_redaction: bool,
}

impl ObservabilityAuditHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        telemetry_domain: &str,
        title: &str,
        severity: &str,
        requires_redaction: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            telemetry_domain: telemetry_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            requires_redaction,
        }
    }
}

/// Evaluates an EDB node against 10 Observability, SIEM, Audit Hash-Chain & Telemetry Secret rules.
#[must_use]
pub fn evaluate_observability_audit_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<ObservabilityAuditHit> {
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

    // 1. OpenTelemetry / OTLP Cleartext Insecure Exporter (CWE-319)
    if (lower.contains("otlp") || lower.contains("opentelemetry"))
        && (compact_low.contains("insecure=true") || compact_low.contains("otlp_insecure=true"))
        && !lower.contains("127.0.0.1")
        && !lower.contains("localhost")
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-otel-cleartext-exporter",
            "CWE-319",
            "OpenTelemetry",
            "OpenTelemetry OTLP exporter transmits telemetry with insecure=True over cleartext",
            "warning",
            false,
        ));
    }

    // 2. Audit Trail Explicitly Disabled or Truncated (CWE-778)
    if compact_low.contains("audit_log_enabled=false")
        || compact_low.contains("disable_audit_trail=true")
        || compact_low.contains("skip_audit=true")
        || compact_low.contains("skip_audit:true")
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-audit-trail-disabled",
            "CWE-778",
            "Audit-Integrity",
            "Security audit trail logging explicitly disabled or bypassed",
            "error",
            false,
        ));
    }

    // 3. SIEM CEF/Syslog Log Forging via Unsanitized Headers (CWE-117)
    if (lower.contains("syslog(") || lower.contains("cef_log(") || lower.contains("siem_emit("))
        && (lower.contains("req.headers") || lower.contains("user_agent") || lower.contains("x-forwarded-for"))
        && !lower.contains("escape")
        && !lower.contains("replace(")
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-siem-log-forging",
            "CWE-117",
            "SIEM-Ingestion",
            "Unsanitized HTTP header interpolated into SIEM/CEF/Syslog line enabling CRLF log forging",
            "warning",
            false,
        ));
    }

    // 4. Secret / Credential Placed in Prometheus Metric Label or OTel Span Attribute (CWE-532)
    if (lower.contains("set_attribute(") || lower.contains(".labels(") || lower.contains("add_tag("))
        && (lower.contains("auth_token")
            || lower.contains("api_key")
            || lower.contains("password")
            || lower.contains("session_token"))
        && !lower.contains("redact")
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-secret-in-metric-or-span",
            "CWE-532",
            "Metrics-Tracing",
            "Sensitive secret/token attached as Prometheus label or OpenTelemetry span attribute",
            "error",
            false,
        ));
    }

    // 5. Public Unauthenticated Prometheus `/metrics` Exposure on 0.0.0.0 (CWE-200)
    if (lower.contains("/metrics") || lower.contains("start_http_server("))
        && lower.contains("0.0.0.0")
        && compact_low.contains("metrics_auth=false")
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-prometheus-metrics-unauth",
            "CWE-200",
            "Prometheus",
            "Prometheus /metrics endpoint exposed on 0.0.0.0 with authentication disabled",
            "warning",
            false,
        ));
    }

    // 6. APM / Sentry `send_default_pii=True` Without Scrubber (CWE-359)
    if (compact_low.contains("send_default_pii=true")
        || compact_low.contains("senddefaultpii:true"))
        && !lower.contains("before_send")
        && !lower.contains("scrub")
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-apm-send-default-pii",
            "CWE-359",
            "APM-Privacy",
            "APM/Sentry SDK enables send_default_pii=True without before_send PII scrubber",
            "warning",
            false,
        ));
    }

    // 7. Tamper-Evident Audit Hash-Chain / Merkle Verification Disabled (CWE-354)
    if compact_low.contains("verify_audit_chain=false")
        || compact_low.contains("skip_merkle_verify=true")
        || compact_low.contains("allow_unsigned_receipt=true")
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-unverified-audit-chain",
            "CWE-354",
            "Tamper-Evidence",
            "Audit receipt hash-chain or Merkle verification disabled breaking non-repudiation",
            "error",
            false,
        ));
    }

    // 8. Hardcoded Observability/SIEM API Key (`NRAK-` New Relic / Splunk HEC / Datadog, Strictly Redacted!, CWE-798)
    let has_obs_secret = (raw_snip.contains("NRAK-")
        || compact_low.contains("splunk_hec_token=\"")
        || compact_low.contains("splunk_hec_token='")
        || compact_low.contains("dd_api_key=\"")
        || compact_low.contains("dd_api_key='"))
        && raw_snip.len() >= 28
        && !lower.contains("example")
        && !lower.contains("redacted")
        && !lower.contains("placeholder");
    if has_obs_secret {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-siem-token-literal",
            "CWE-798",
            "SIEM-Secrets",
            "Hardcoded SIEM/APM telemetry token (Splunk HEC / Datadog / New Relic) detected (redacted)",
            "error",
            true,
        ));
    }

    // 9. Security Alert Blindspot / Critical Alert Suppression (CWE-693)
    if compact_low.contains("silence_critical_alerts=true")
        || compact_low.contains("drop_security_events=true")
        || compact_low.contains("suppress_all_alerts=true")
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-security-alert-blindspot",
            "CWE-693",
            "Alerting-SOAR",
            "Security alerting pipeline silently drops or suppresses critical security events",
            "error",
            false,
        ));
    }

    // 10. Elasticsearch / OpenSearch Security Disabled or Cert Verification Off (CWE-306)
    if compact_low.contains("xpack.security.enabled:false")
        || (lower.contains("elasticsearch(") && compact_low.contains("verify_certs=false"))
    {
        hits.push(ObservabilityAuditHit::new(
            "fdai-ql/obs-elasticsearch-insecure",
            "CWE-306",
            "Log-Store",
            "Elasticsearch/OpenSearch disables xpack.security or TLS certificate verification",
            "error",
            false,
        ));
    }

    hits
}

/// Returns the 6 Observability, SIEM & Audit Integrity domains covered by FDAI.
#[must_use]
pub fn observability_audit_coverage() -> &'static [&'static str] {
    &[
        "OTEL-TLS-TRANSPORT",
        "AUDIT-TRAIL-COMPLETENESS",
        "SIEM-LOG-INTEGRITY",
        "METRIC-SPAN-SCRUBBING",
        "TAMPER-EVIDENT-MERKLE",
        "LOGSTORE-AUTH-HARDENING",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn obs_node() -> EdbNode {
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
    fn covers_all_10_observability_siem_audit_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(observability_audit_coverage().len(), 6);
        let fake_nr = concat!("const k = '", "NRAK-", "ABCDEFGHIJKLMNOPQRSTUVWXYZ01';");
        let cases = [
            ("OTLPSpanExporter(endpoint='collector.prod:4317', insecure=True)", "fdai-ql/obs-otel-cleartext-exporter", false),
            ("configure(audit_log_enabled=False)", "fdai-ql/obs-audit-trail-disabled", false),
            ("cef_log('login', req.headers['user-agent'])", "fdai-ql/obs-siem-log-forging", false),
            ("span.set_attribute('auth_token', tok)", "fdai-ql/obs-secret-in-metric-or-span", false),
            ("start_http_server(9090, addr='0.0.0.0', metrics_auth=False)", "fdai-ql/obs-prometheus-metrics-unauth", false),
            ("sentry_sdk.init(dsn=dsn, send_default_pii=True)", "fdai-ql/obs-apm-send-default-pii", false),
            ("audit.replay(verify_audit_chain=False)", "fdai-ql/obs-unverified-audit-chain", false),
            (fake_nr, "fdai-ql/obs-siem-token-literal", true),
            ("soar_policy(drop_security_events=True)", "fdai-ql/obs-security-alert-blindspot", false),
            ("Elasticsearch(['https://es:9200'], verify_certs=False)", "fdai-ql/obs-elasticsearch-insecure", false),
        ];
        for (code, expected, expect_redact) in cases {
            let n = obs_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_observability_audit_node(&n, code, &low, &compact);
            let m = hits.iter().find(|h| h.rule_id == expected);
            assert!(m.is_some(), "expected {expected} for: {code}");
            assert_eq!(m.map(|h| h.requires_redaction), Some(expect_redact));
        }

        let safe_twins = [
            "sentry_sdk.init(dsn=dsn, send_default_pii=False)",
            "Elasticsearch(['https://es:9200'], verify_certs=True)",
            "configure(audit_log_enabled=True)",
            "OTLPSpanExporter(endpoint='http://127.0.0.1:4317', insecure=True)",
        ];
        for safe in safe_twins {
            let n = obs_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_observability_audit_node(&n, safe, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

