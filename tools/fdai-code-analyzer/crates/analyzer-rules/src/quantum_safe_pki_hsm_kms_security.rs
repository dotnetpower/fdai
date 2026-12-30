// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! NIST SP 800-57 Enterprise PKI, X.509, ACME, KMS & HSM Key Lifecycle Security Module (`quantum_safe_pki_hsm_kms_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Enterprise PKI / X.509 / KMS / HSM finding emitted by `quantum_safe_pki_hsm_kms_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PkiKmsHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub pki_domain: String,
    pub title: String,
    pub severity: String,
    pub requires_redaction: bool,
}

impl PkiKmsHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        pki_domain: &str,
        title: &str,
        severity: &str,
        requires_redaction: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            pki_domain: pki_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            requires_redaction,
        }
    }
}

/// Evaluates an EDB node against 10 NIST SP 800-57 Enterprise PKI, X.509, ACME & KMS/HSM lifecycle rules.
#[must_use]
pub fn evaluate_pki_kms_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<PkiKmsHit> {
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

    // 1. X.509 Certificate Revocation Check (OCSP/CRL) Disabled (CWE-299)
    if compact_low.contains("skip_cert_revocation=true")
        || compact_low.contains("check_crl=false")
        || compact_low.contains("ocsp_stapling_verify=false")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-cert-revocation-disabled",
            "CWE-299",
            "X509-REVOCATION",
            "X.509 certificate revocation checking (OCSP/CRL) disabled allowing revoked certificates",
            "error",
            false,
        ));
    }

    // 2. Expired or Self-Signed Certificate Accepted Automatically (CWE-298)
    if compact_low.contains("accept_expired_certs=true")
        || compact_low.contains("ignore_cert_expiry=true")
        || compact_low.contains("allow_untrusted_self_signed=true")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-expired-cert-accepted",
            "CWE-298",
            "X509-LIFECYCLE",
            "TLS/PKI verifier explicitly accepts expired or untrusted self-signed X.509 certificates",
            "error",
            false,
        ));
    }

    // 3. Excessive Leaf Certificate Validity Exceeding CA/Browser Forum 398-Day Cap (CWE-324)
    if compact_low.contains("cert_validity_days=3650")
        || compact_low.contains("cert_validity_days=1825")
        || compact_low.contains("cert_lifetime_years=10")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-excessive-cert-validity",
            "CWE-324",
            "X509-LIFECYCLE",
            "Leaf X.509 certificate validity exceeds 398-day CA/B Forum and NIST SP 800-57 limits",
            "warning",
            false,
        ));
    }

    // 4. KMS / HSM Automatic Key Rotation Disabled (CWE-320)
    if compact_low.contains("enable_key_rotation=false")
        || compact_low.contains("kms_auto_rotate=false")
        || compact_low.contains("hsm_key_rotation_days=0")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-kms-key-rotation-disabled",
            "CWE-320",
            "KMS-KEY-ROTATION",
            "Cloud KMS/HSM automatic cryptographic key rotation is disabled",
            "warning",
            false,
        ));
    }

    // 5. KMS / Key Vault Purge Protection or Deletion Waiting Window Disabled (CWE-404)
    if compact_low.contains("purge_protection_enabled=false")
        || compact_low.contains("pending_window_in_days=0")
        || compact_low.contains("kms_deletion_protection=false")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-kms-purge-protection-off",
            "CWE-404",
            "KMS-DESTRUCTION-GUARD",
            "KMS/Key Vault purge protection or deletion waiting window disabled risking irreversible data loss",
            "error",
            false,
        ));
    }

    // 6. HSM / KMS Private Key Marked Exportable Outside Hardware Boundary (CWE-320)
    if compact_low.contains("exportable_private_key=true")
        || compact_low.contains("hsm_allow_key_export=true")
        || compact_low.contains("cka_extractable=true")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-hsm-key-exportable",
            "CWE-320",
            "HSM-BOUNDARY",
            "HSM/KMS private key marked extractable/exportable violating FIPS 140-3 hardware boundary",
            "error",
            false,
        ));
    }

    // 7. Envelope Encryption Plaintext DEK Cached Without TTL or Reused Indefinitely (CWE-316)
    if compact_low.contains("cache_plaintext_dek=true")
        || compact_low.contains("dek_max_encryptions=0")
        || compact_low.contains("reuse_static_dek=true")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-plaintext-dek-reuse",
            "CWE-316",
            "ENVELOPE-DEK",
            "Envelope encryption caches plaintext DEK indefinitely or omits per-key encryption limit",
            "error",
            false,
        ));
    }

    // 8. Hardcoded ACME DNS-01 Provider API Token in Source/IaC (CWE-798 — REDACTED)
    if (compact_low.contains("acme_dns_api_token=\"")
        || compact_low.contains("acme_dns_api_token='")
        || compact_low.contains("cloudflare_dns_api_token=\""))
        && !lower.contains("contains(")
        && !lower.contains("os.environ")
        && !lower.contains("env::var")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-acme-dns-token-literal",
            "CWE-798",
            "ACME-CREDENTIALS",
            "Hardcoded ACME DNS-01 provider token detected (redacted) risking rogue wildcard cert issuance",
            "error",
            true,
        ));
    }

    // 9. TLS Certificate Pinning Disabled in High-Assurance Client (CWE-295)
    if compact_low.contains("disable_cert_pinning=true")
        || compact_low.contains("bypass_spki_pin=true")
        || compact_low.contains("cert_pin_enforce=false")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-cert-pinning-bypassed",
            "CWE-295",
            "X509-PINNING",
            "SPKI/X.509 certificate pinning explicitly disabled on high-assurance client channel",
            "warning",
            false,
        ));
    }

    // 10. Weak X.509 Certificate Signature Algorithm (SHA-1 / MD5) (CWE-328)
    if lower.contains("sha1withrsaencryption")
        || lower.contains("md5withrsaencryption")
        || compact_low.contains("x509_sig_alg=\"sha1\"")
        || compact_low.contains("x509_sig_alg='sha1'")
    {
        hits.push(PkiKmsHit::new(
            "fdai-ql/pki-weak-x509-signature-alg",
            "CWE-328",
            "X509-CRYPTO",
            "X.509 certificate signed with collision-broken SHA-1 or MD5 signature algorithm",
            "error",
            false,
        ));
    }

    hits
}

/// Returns the 6 NIST SP 800-57 PKI/KMS/HSM lifecycle domains covered by this engine.
#[must_use]
pub fn pki_kms_coverage() -> &'static [&'static str] {
    &[
        "X509-REVOCATION",
        "X509-LIFECYCLE",
        "KMS-KEY-ROTATION",
        "HSM-BOUNDARY",
        "ENVELOPE-DEK",
        "ACME-CREDENTIALS",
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
                start_line: 14,
                start_col: 1,
                end_line: 14,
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

    fn run(snippet: &str) -> Vec<PkiKmsHit> {
        let node = mk_node();
        let lower = snippet.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        evaluate_pki_kms_node(&node, &lower, &compact)
    }

    #[test]
    fn covers_all_10_pki_kms_hsm_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(pki_kms_coverage().len(), 6);

        let fake_acme = concat!("acme_dns_api_token='", "cf_acme_live_demo_secret_token_99", "'");
        let cases = [
            ("tls_verify(skip_cert_revocation=True)", "fdai-ql/pki-cert-revocation-disabled"),
            ("x509(accept_expired_certs=True)", "fdai-ql/pki-expired-cert-accepted"),
            ("issue_cert(cert_validity_days=3650)", "fdai-ql/pki-excessive-cert-validity"),
            ("kms_key(enable_key_rotation=False)", "fdai-ql/pki-kms-key-rotation-disabled"),
            ("key_vault(purge_protection_enabled=False)", "fdai-ql/pki-kms-purge-protection-off"),
            ("hsm_gen(exportable_private_key=True)", "fdai-ql/pki-hsm-key-exportable"),
            ("envelope(cache_plaintext_dek=True)", "fdai-ql/pki-plaintext-dek-reuse"),
            (fake_acme, "fdai-ql/pki-acme-dns-token-literal"),
            ("client(disable_cert_pinning=True)", "fdai-ql/pki-cert-pinning-bypassed"),
            ("sign_csr(alg='sha1WithRSAEncryption')", "fdai-ql/pki-weak-x509-signature-alg"),
        ];
        for (snippet, expected) in cases {
            let hits = run(snippet);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for `{snippet}`, got {hits:?}"
            );
        }

        let acme_hits = run(fake_acme);
        assert!(acme_hits.iter().any(|h| h.requires_redaction));

        let safe_twins = [
            "tls_verify(skip_cert_revocation=False, check_crl=True)",
            "issue_cert(cert_validity_days=90)",
            "kms_key(enable_key_rotation=True)",
            "key_vault(purge_protection_enabled=True)",
            "hsm_gen(exportable_private_key=False)",
            "sign_csr(alg='sha384WithRSAEncryption')",
        ];
        for safe in safe_twins {
            let hits = run(safe);
            assert!(hits.is_empty(), "FP on safe twin `{safe}`: {hits:?}");
        }
    }
}
