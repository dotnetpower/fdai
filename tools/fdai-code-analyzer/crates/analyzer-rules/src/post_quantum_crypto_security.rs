// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Post-Quantum Cryptography (NIST FIPS 203/204/205 & CNSA 2.0) & CBOM Readiness Module (`post_quantum_crypto_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Post-Quantum Cryptography / CBOM readiness finding emitted by `post_quantum_crypto_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostQuantumCryptoHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub pqc_standard: String,
    pub title: String,
    pub severity: String,
}

impl PostQuantumCryptoHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        pqc_standard: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            pqc_standard: pqc_standard.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 NIST PQC / CNSA 2.0 / CBOM / AEAD Nonce-Reuse rules.
#[must_use]
pub fn evaluate_post_quantum_crypto_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<PostQuantumCryptoHit> {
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

    // 1. RSA Key Exchange without PFS (HNDL quantum-vulnerable, FIPS 203 ML-KEM migration)
    if lower.contains("tls_rsa_with_") || lower.contains("kex_rsa") {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-rsa-key-exchange",
            "CWE-327",
            "FIPS-203-ML-KEM",
            "Legacy RSA key exchange lacks forward secrecy and is broken by Harvest-Now-Decrypt-Later quantum attacks",
            "error",
        ));
    }

    // 2. Weak Finite-Field Diffie-Hellman (modp1024 / dhparam 1024 / weak DHParameters)
    if lower.contains("modp1024")
        || lower.contains("dhparam 1024")
        || (lower.contains("dhparameters") && compact_low.contains("1024"))
    {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-dh-static-kex",
            "CWE-327",
            "FIPS-203-ML-KEM",
            "Weak 1024-bit finite-field Diffie-Hellman parameters vulnerable to Logjam and quantum Shor attacks",
            "error",
        ));
    }

    // 3. Long-lived Classical Root/Code-Signing Cert (>10y) without Hybrid PQC Signature (FIPS 204 ML-DSA)
    if (compact_low.contains("validity_days=3650")
        || compact_low.contains("validity_days:3650")
        || compact_low.contains("cert_years=10")
        || compact_low.contains("cert_years=20"))
        && !lower.contains("ml-dsa")
        && !lower.contains("slh-dsa")
        && !lower.contains("dilithium")
    {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-classical-long-lived-cert",
            "CWE-326",
            "FIPS-204-ML-DSA",
            "Long-lived (>=10y) classical certificate provisioned without hybrid ML-DSA/SLH-DSA PQC plan",
            "warning",
        ));
    }

    // 4. Deprecated SHA-1 / MD5 Digital Signatures (CWE-328)
    if lower.contains("sha1withrsa")
        || lower.contains("md5withrsa")
        || lower.contains("sha1withecdsa")
        || lower.contains("signaturealgorithm::sha1")
    {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-sha1-signature",
            "CWE-328",
            "CNSA-2.0",
            "Broken SHA-1 or MD5 digital signature algorithm used; migrate to SHA-384/ML-DSA",
            "error",
        ));
    }

    // 5. Unauthenticated / Legacy Block Ciphers (AES-ECB / 3DES / DESede / RC4 / Blowfish)
    if lower.contains("aes-128-ecb")
        || lower.contains("aes-256-ecb")
        || (lower.contains("aes/ecb/") && !lower.contains(".getproperty("))
        || lower.contains("desede")
        || lower.contains("cipher.new(key, aes.mode_ecb)")
        || compact_low.contains("aes.mode_ecb")
    {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-ecb-or-legacy-cipher",
            "CWE-327",
            "CNSA-2.0",
            "Unauthenticated AES-ECB or legacy 3DES/DESede cipher mode detected; use AES-256-GCM",
            "error",
        ));
    }

    // 6. Grover-Weakened 128-bit Symmetric Archival Encryption (CNSA 2.0 requires 256-bit)
    if (lower.contains("aes-128-gcm") || lower.contains("aes_128_gcm") || lower.contains("aes128gcm"))
        && (lower.contains("archive") || lower.contains("backup") || lower.contains("vault") || lower.contains("long_term"))
    {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-grover-short-symmetric",
            "CWE-326",
            "CNSA-2.0",
            "128-bit symmetric cipher on long-term archival/vault data provides only 64-bit post-quantum security; use AES-256-GCM",
            "warning",
        ));
    }

    // 7. Catastrophic AEAD Nonce Reuse (Static / All-Zero Nonce in AES-GCM or ChaCha20-Poly1305, CWE-323)
    let static_aead_nonce = compact_low.contains("nonce=b\"\\x00")
        || compact_low.contains("nonce=b'\\x00")
        || compact_low.contains("nonce=[0u8;12]")
        || compact_low.contains("nonce=[0;12]")
        || compact_low.contains("nonce=\"000000000000\"")
        || compact_low.contains("nonce='000000000000'");
    let has_random_nonce = lower.contains("urandom") || lower.contains("osrng") || lower.contains("randombytes");
    if static_aead_nonce && !has_random_nonce {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-aead-nonce-reuse",
            "CWE-323",
            "AEAD-Integrity",
            "Static or all-zero AEAD nonce causes catastrophic AES-GCM/ChaCha20-Poly1305 key recovery",
            "error",
        ));
    }

    // 8. Obsolete KDFs (EVP_BytesToKey / PBKDF1 / PBKDF2WithHmacSHA1)
    if lower.contains("evp_bytestokey")
        || lower.contains("pbkdf1")
        || lower.contains("pbkdf2withhmacsha1")
    {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-obsolete-kdf",
            "CWE-916",
            "CNSA-2.0",
            "Obsolete KDF (EVP_BytesToKey / PBKDF1 / PBKDF2-SHA1); migrate to Argon2id or PBKDF2-SHA256+",
            "warning",
        ));
    }

    // 9. Explicit Post-Quantum Hybrid KEM Downgrade / Opt-Out
    if compact_low.contains("disable_pq_kex=true")
        || compact_low.contains("disable_pq_kex:true")
        || compact_low.contains("x25519mlkem768=false")
        || compact_low.contains("hybrid_pqc=false")
    {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-hybrid-kem-disabled",
            "CWE-757",
            "FIPS-203-ML-KEM",
            "TLS/KEM explicitly disables NIST FIPS 203 hybrid post-quantum key exchange (X25519MLKEM768)",
            "warning",
        ));
    }

    // 10. Short/Trivial HMAC Signing Key (<32 bytes literal)
    if (lower.contains("hmac.new(") || lower.contains("createhmac("))
        && (compact_low.contains("b\"secret\"")
            || compact_low.contains("b'secret'")
            || compact_low.contains("\"secret\"")
            || compact_low.contains("'secret'"))
    {
        hits.push(PostQuantumCryptoHit::new(
            "fdai-ql/pqc-weak-hmac-key",
            "CWE-321",
            "CNSA-2.0",
            "Trivial hardcoded HMAC signing key detected; provision >=256-bit KMS key",
            "error",
        ));
    }

    hits
}

/// Returns NIST PQC / CNSA 2.0 readiness taxonomy covered by FDAI CBOM analyzer.
#[must_use]
pub fn pqc_readiness_taxonomy() -> &'static [&'static str] {
    &[
        "NIST-FIPS-203-ML-KEM",
        "NIST-FIPS-204-ML-DSA",
        "NIST-FIPS-205-SLH-DSA",
        "CNSA-2.0-AES-256-GCM",
        "CNSA-2.0-SHA-384",
        "AEAD-NONCE-UNIQUENESS",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn pqc_node() -> EdbNode {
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
    fn covers_all_10_pqc_cbom_rules_with_zero_fp_safe_twins() {
        assert_eq!(pqc_readiness_taxonomy().len(), 6);
        let cases = [
            ("ciphers = 'TLS_RSA_WITH_AES_256_CBC_SHA'", "fdai-ql/pqc-rsa-key-exchange"),
            ("openssl dhparam 1024", "fdai-ql/pqc-dh-static-kex"),
            ("issue_root_cert(validity_days=3650, alg='ECDSA')", "fdai-ql/pqc-classical-long-lived-cert"),
            ("Signature.getInstance(\"SHA1withRSA\")", "fdai-ql/pqc-sha1-signature"),
            ("Cipher.getInstance(\"AES/ECB/PKCS5Padding\")", "fdai-ql/pqc-ecb-or-legacy-cipher"),
            ("encrypt_archive(data, alg='AES-128-GCM')", "fdai-ql/pqc-grover-short-symmetric"),
            ("let nonce = [0u8; 12];", "fdai-ql/pqc-aead-nonce-reuse"),
            ("SecretKeyFactory.getInstance(\"PBKDF2WithHmacSHA1\")", "fdai-ql/pqc-obsolete-kdf"),
            ("tls_cfg(disable_pq_kex=True)", "fdai-ql/pqc-hybrid-kem-disabled"),
            ("hmac.new(b'secret', msg, hashlib.sha256)", "fdai-ql/pqc-weak-hmac-key"),
        ];
        for (code, expected) in cases {
            let n = pqc_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_post_quantum_crypto_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            "issue_root_cert(validity_days=3650, alg='ML-DSA-65')",
            "encrypt_archive(data, alg='AES-256-GCM')",
            "nonce = os.urandom(12)",
            "SecretKeyFactory.getInstance(\"PBKDF2WithHmacSHA256\")",
            "tls_cfg(kex='X25519MLKEM768')",
        ];
        for safe in safe_twins {
            let n = pqc_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_post_quantum_crypto_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
    #[test]
    fn ignores_java_properties_fallback_default_ecb_string() {
        let n = pqc_node();
        let s = "algorithm = props.getproperty(\"cryptoalg2\", \"aes/ecb/pkcs5padding\")";
        assert!(evaluate_post_quantum_crypto_node(&n, s, &s.replace(' ', "")).is_empty());
    }
}
