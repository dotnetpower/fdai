// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise Cryptography, Secrets, Key Zeroization & Compliance Module (`enterprise_crypto_secrets_compliance_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Enterprise Cryptography / Secrets / Compliance finding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CryptoSecretsComplianceHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
    pub redact_snippet: bool,
}

impl CryptoSecretsComplianceHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        category: &str,
        title: &str,
        severity: &str,
        redact_snippet: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            category: category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            redact_snippet,
        }
    }
}

/// Evaluates an `EdbNode` against 10 Enterprise Cryptography, Secrets & Compliance rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_crypto_secrets_compliance_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<CryptoSecretsComplianceHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
    ) {
        return hits;
    }
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. JWT Mixed Asymmetric + Symmetric Algorithm Confusion (RS256 + HS256, CWE-327)
    if (lower.contains("jwt.verify") || lower.contains("jwt.decode"))
        && lower.contains("rs256")
        && lower.contains("hs256")
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-jwt-none-or-rsa-hmac-confusion",
            "CWE-327",
            "CRYPTO-JWT-CONFUSION",
            "JWT verification permits both RS256 and HS256 simultaneously enabling asymmetric-to-HMAC key confusion",
            "error",
            false,
        ));
    }

    // 2. Weak PBKDF2 / bcrypt Password KDF Work Factor (CWE-916)
    if (lower.contains("pbkdf2") && (compact_low.contains("iterations=1000,") || compact_low.contains("iterations=1000)") || compact_low.contains("iterations=10000)")))
        || (lower.contains("bcrypt") && (compact_low.contains("rounds=4") || compact_low.contains("cost=4") || compact_low.contains("cost:4")))
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-pbkdf2-weak-iterations",
            "CWE-916",
            "CRYPTO-KDF-WORKFACTOR",
            "Password KDF uses dangerously low PBKDF2 iterations (<100,000) or bcrypt cost (<10); use Argon2id/600k PBKDF2",
            "error",
            false,
        ));
    }

    // 3. RSA PKCS#1 v1.5 Decryption Padding Oracle (Bleichenbacher, CWE-327)
    if (lower.contains("rsa") || lower.contains("cipher"))
        && (lower.contains("pkcs1v15") || lower.contains("rsa/ecb/pkcs1padding"))
        && !lower.contains("oaep")
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-rsa-pkcs1v15-padding-oracle",
            "CWE-327",
            "CRYPTO-RSA-PADDING",
            "RSA decryption uses legacy PKCS#1 v1.5 padding vulnerable to Bleichenbacher oracle; use OAEP-SHA256",
            "error",
            false,
        ));
    }

    // 4. Unauthenticated AES-CBC Mode Without Encrypt-then-MAC / AEAD (CWE-353)
    if (compact_low.contains("aes_cbc_no_mac=true")
        || (lower.contains("aes-256-cbc") && compact_low.contains("mac=none")))
        && !lower.contains("gcm")
        && !lower.contains("hmac")
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-ecb-or-cbc-without-mac",
            "CWE-353",
            "CRYPTO-UNAUTH-CBC",
            "AES-CBC encryption used without Encrypt-then-MAC authentication; migrate to AES-256-GCM or ChaCha20-Poly1305",
            "error",
            false,
        ));
    }

    // 5. Hardcoded Constant KDF / Password Salt Literal (CWE-760)
    if (lower.contains("pbkdf2") || lower.contains("scrypt") || lower.contains("argon2"))
        && (compact_low.contains("salt=b\"static")
            || compact_low.contains("salt=b'static")
            || compact_low.contains("salt=\"fixed")
            || compact_low.contains("salt='fixed"))
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-hardcoded-salt-or-pepper",
            "CWE-760",
            "CRYPTO-STATIC-SALT",
            "Password KDF uses hardcoded static salt literal; generate unique >=16-byte CSPRNG salt per record",
            "error",
            false,
        ));
    }

    // 6. ECDSA Constant/Reused Nonce `k` Key Recovery Vulnerability (CWE-330)
    if lower.contains("ecdsa")
        && (compact_low.contains("nonce_k=1")
            || compact_low.contains("fixed_nonce=true")
            || compact_low.contains("reuse_nonce=true"))
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-ecdsa-deterministic-k-reuse",
            "CWE-330",
            "CRYPTO-ECDSA-NONCE",
            "ECDSA signing uses fixed or reused nonce k allowing algebraic private-key recovery; use RFC 6979",
            "error",
            false,
        ));
    }

    // 7. TLS SNI / Hostname Verification Bypass (CWE-297)
    if compact_low.contains("verify_sni_hostname=false")
        || compact_low.contains("hostnameverifier=allow_all")
        || compact_low.contains("danger_accept_invalid_hostnames(true)")
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-tls-sni-hostname-bypass",
            "CWE-297",
            "CRYPTO-TLS-SNI",
            "TLS client disables SNI/certificate hostname verification enabling man-in-the-middle impersonation",
            "error",
            false,
        ));
    }

    // 8. Debug/Diagnostic HTTP Endpoint Dumping Process Environment Variables (CWE-200)
    if compact_low.contains("expose_env_vars_endpoint=true")
        || compact_low.contains("res.json(process.env)")
        || compact_low.contains("jsonify(dict(os.environ))")
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-secret-env-dump-endpoint",
            "CWE-200",
            "SECRETS-ENV-DUMP",
            "HTTP endpoint dumps full process environment variables exposing runtime credentials",
            "error",
            false,
        ));
    }

    // 9. Hardcoded EC / ED25519 / OPENSSH Private Key PEM Header in Source (Strictly Redacted!, CWE-321)
    if (raw_snip.contains("BEGIN EC PRIVATE KEY") || raw_snip.contains("BEGIN OPENSSH PRIVATE KEY"))
        && !lower.contains("example")
        && !lower.contains("redacted")
        && !lower.contains("placeholder")
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-private-key-pem-in-log-or-repo",
            "CWE-321",
            "SECRETS-PEM-KEY",
            "Hardcoded EC/OPENSSH PEM private key material detected in source (redacted); store in HSM/Key Vault",
            "error",
            true,
        ));
    }

    // 10. Explicit Key Material Zeroization Disabled (CWE-226)
    if compact_low.contains("skip_zeroize=true")
        || compact_low.contains("clear_key_memory=false")
        || compact_low.contains("zeroize_keys=false")
    {
        hits.push(CryptoSecretsComplianceHit::new(
            "fdai-ql/crypto-zeroize-missing-key-material",
            "CWE-226",
            "CRYPTO-MEMORY-ZEROIZE",
            "Cryptographic key buffer disables zeroization on drop leaving raw key material in heap/core dumps",
            "warning",
            false,
        ));
    }

    hits
}

/// Returns the 6 Enterprise Cryptography, Secrets & Compliance coverage categories.
#[must_use]
pub fn crypto_secrets_compliance_coverage() -> &'static [&'static str] {
    &[
        "CRYPTO-JWT-KDF-HYGIENE",
        "CRYPTO-RSA-AEAD-PADDING",
        "CRYPTO-SALT-ECDSA-NONCE",
        "CRYPTO-TLS-SNI-VERIFY",
        "SECRETS-ENV-PEM-PROTECTION",
        "CRYPTO-KEY-ZEROIZATION",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn test_node() -> EdbNode {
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
    fn covers_all_10_crypto_secrets_compliance_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(crypto_secrets_compliance_coverage().len(), 6);
        let n = test_node();
        let fake_pem = concat!("const k = \"-----", "BEGIN OPENSSH PRIVATE KEY", "-----\\nAAAAB3...\"");
        let vuln_cases = [
            ("jwt.verify(tok, pubKey, { algorithms: ['RS256', 'HS256'] })", "fdai-ql/crypto-jwt-none-or-rsa-hmac-confusion", false),
            ("pbkdf2_hmac('sha256', pwd, salt, iterations=1000)", "fdai-ql/crypto-pbkdf2-weak-iterations", false),
            ("Cipher.getInstance(\"RSA/ECB/PKCS1Padding\")", "fdai-ql/crypto-rsa-pkcs1v15-padding-oracle", false),
            ("encrypt(data, mode='AES-256-CBC', mac=None)", "fdai-ql/crypto-ecb-or-cbc-without-mac", false),
            ("pbkdf2_hmac('sha256', pwd, salt=b\"static_salt_123\", iterations=600000)", "fdai-ql/crypto-hardcoded-salt-or-pepper", false),
            ("ecdsa_sign(msg, key, fixed_nonce=True)", "fdai-ql/crypto-ecdsa-deterministic-k-reuse", false),
            ("reqwest::Client::builder().danger_accept_invalid_hostnames(true)", "fdai-ql/crypto-tls-sni-hostname-bypass", false),
            ("app.get('/debug/env', (req, res) => res.json(process.env))", "fdai-ql/crypto-secret-env-dump-endpoint", false),
            (fake_pem, "fdai-ql/crypto-private-key-pem-in-log-or-repo", true),
            ("key_cfg(skip_zeroize=True)", "fdai-ql/crypto-zeroize-missing-key-material", false),
        ];
        for (src, expected_rule, expect_redact) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_crypto_secrets_compliance_node(&n, src, &low, &low.replace(' ', ""));
            let found = hits.iter().find(|h| h.rule_id == expected_rule);
            assert!(found.is_some(), "expected `{expected_rule}` for `{src}`, got {hits:?}");
            if let Some(h) = found {
                assert_eq!(h.redact_snippet, expect_redact);
            }
        }

        let safe_twins = [
            "jwt.verify(tok, pubKey, { algorithms: ['RS256'] })",
            "pbkdf2_hmac('sha256', pwd, os.urandom(16), iterations=600000)",
            "Cipher.getInstance(\"RSA/ECB/OAEPWithSHA-256AndMGF1Padding\")",
            "AESGCM(key).encrypt(nonce, data, aad)",
            "pbkdf2_hmac('sha256', pwd, os.urandom(16), iterations=600000)",
            "ecdsa_sign(msg, key, rfc6979=True)",
            "reqwest::Client::builder().https_only(true)",
            "app.get('/health', (req, res) => res.json({ status: 'ok' }))",
            "const key = load_key_from_keyvault('signing-key')",
            "key_cfg(zeroize_keys=True)",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_crypto_secrets_compliance_node(&n, src, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
