// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deep Cryptographic & Transport Protocol Security Module (`crypto_protocol_security`).
//! Layer: L6/L7 | Domain: autonomous_synth/crypto_protocol_security
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single cryptographic or transport protocol finding emitted by `crypto_protocol_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CryptoProtocolHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub protocol_family: String,
    pub title: String,
    pub severity: String,
}

impl CryptoProtocolHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        protocol_family: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            protocol_family: protocol_family.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node for weak asymmetric keys, Bleichenbacher PKCS#1 v1.5, static salt/IV,
/// weak password KDF cost, deprecated TLS/SSL protocols, disabled hostname checks, predictable PRNG
/// seeds, and JWT algorithm confusion.
#[must_use]
pub fn evaluate_crypto_protocol_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<CryptoProtocolHit> {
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

    // 1. Weak Asymmetric Key Size (RSA/DSA < 2048 bits, weak EC curves, CWE-326)
    let weak_rsa_size = (lower.contains("generate_private_key")
        || lower.contains("rsa.generatekey")
        || lower.contains("keypairgenerator")
        || lower.contains("generatekeypair")
        || lower.contains("rsa_generate"))
        && (compact_low.contains("1024")
            || compact_low.contains("512")
            || compact_low.contains("768"));
    let weak_ec_curve = lower.contains("secp192r1")
        || lower.contains("prime192v1")
        || lower.contains("sect163k1")
        || lower.contains("secp160r1");
    if weak_rsa_size || weak_ec_curve {
        hits.push(CryptoProtocolHit::new(
            "fdai-ql/crypto-weak-key-size",
            "CWE-326",
            "AsymmetricCrypto",
            "Insufficient asymmetric cryptographic key strength (RSA/DSA < 2048-bit or weak EC curve)",
            "error",
        ));
    }

    // 2. RSA PKCS#1 v1.5 Encryption Padding (Bleichenbacher padding oracle, CWE-780)
    let rsa_pkcs1v15 = lower.contains("padding.pkcs1v15")
        || lower.contains("rsa/ecb/pkcs1padding")
        || lower.contains("encryptpkcs1v15")
        || lower.contains("decryptpkcs1v15")
        || lower.contains("rsa_pkcs1_padding");
    if rsa_pkcs1v15 && !lower.contains("oaep") {
        hits.push(CryptoProtocolHit::new(
            "fdai-ql/crypto-rsa-pkcs1v15",
            "CWE-780",
            "AsymmetricPadding",
            "RSA encryption uses legacy PKCS#1 v1.5 padding vulnerable to Bleichenbacher oracle; use OAEP",
            "warning",
        ));
    }

    // 3. Static / Hardcoded KDF Salt or Cipher IV (CWE-329)
    let static_salt_or_iv = ((lower.contains("pbkdf2_hmac") || lower.contains("scrypt("))
        && (compact_low.contains("salt=b\"")
            || compact_low.contains("salt=b'")
            || compact_low.contains("salt=\"")
            || compact_low.contains("salt='")))
        || ((lower.contains("createcipheriv(") || lower.contains("aes.new("))
            && (compact_low.contains("iv=b\"")
                || compact_low.contains("iv=b'")
                || compact_low.contains("\"0000000000000000\"")
                || compact_low.contains("'0000000000000000'")))
        || lower.contains("ivparameterspec(new byte[]{");
    let has_random_source = lower.contains("urandom")
        || lower.contains("randombytes")
        || lower.contains("securerandom")
        || lower.contains("osrng");
    if static_salt_or_iv && !has_random_source {
        hits.push(CryptoProtocolHit::new(
            "fdai-ql/crypto-static-salt-or-iv",
            "CWE-329",
            "SymmetricKdf",
            "Hardcoded or static salt/IV used in symmetric cipher or password KDF",
            "error",
        ));
    }

    // 4. Weak Password Hashing / Low KDF Work Factor (CWE-916)
    let weak_bcrypt = (lower.contains("bcrypt.gensalt(") || lower.contains("bcrypt.hash("))
        && (compact_low.contains("rounds=4")
            || compact_low.contains("rounds=5")
            || compact_low.contains("rounds=6")
            || compact_low.contains("rounds=7")
            || compact_low.contains("rounds=8")
            || compact_low.contains(",4)")
            || compact_low.contains(",5)")
            || compact_low.contains(",6)"));
    let weak_pbkdf2 = lower.contains("pbkdf2_hmac(")
        && (compact_low.contains(",1000)")
            || compact_low.contains(",10000)")
            || compact_low.contains("iterations=1000")
            || compact_low.contains("iterations=10000"));
    if weak_bcrypt || weak_pbkdf2 {
        hits.push(CryptoProtocolHit::new(
            "fdai-ql/crypto-weak-password-kdf",
            "CWE-916",
            "PasswordHashing",
            "Password KDF configured with insufficient computational effort (bcrypt < 10 or PBKDF2 < 100k)",
            "warning",
        ));
    }

    // 5. Deprecated TLS 1.0 / 1.1 / SSLv2 / SSLv3 Protocols in Application Code (CWE-327)
    let deprecated_tls = lower.contains("protocol_tlsv1_1")
        || (lower.contains("protocol_tlsv1") && !lower.contains("protocol_tlsv1_2") && !lower.contains("protocol_tlsv1_3"))
        || lower.contains("protocol_sslv2")
        || lower.contains("protocol_sslv3")
        || lower.contains("tls.versiontls10")
        || lower.contains("tls.versiontls11")
        || lower.contains("sslcontext.getinstance(\"tlsv1\")")
        || lower.contains("sslcontext.getinstance(\"tlsv1.1\")")
        || lower.contains("securityprotocoltype.tls11")
        || compact_low.contains("minversion:\"tlsv1\"")
        || compact_low.contains("minversion:'tlsv1'")
        || compact_low.contains("minversion:\"tlsv1.1\"");
    if deprecated_tls {
        hits.push(CryptoProtocolHit::new(
            "fdai-ql/crypto-deprecated-tls-protocol",
            "CWE-327",
            "TransportTls",
            "Deprecated TLS 1.0/1.1 or SSLv2/v3 protocol enabled in application code; require TLS 1.2+",
            "error",
        ));
    }

    // 6. TLS Certificate Hostname Verification Disabled (CWE-297)
    let hostname_verify_off = compact_low.contains("check_hostname=false")
        || compact_low.contains("insecureskipverify:true")
        || lower.contains("allow_all_hostname_verifier")
        || lower.contains("noophostnameverifier")
        || compact_low.contains("rejectunauthorized:false");
    if hostname_verify_off {
        hits.push(CryptoProtocolHit::new(
            "fdai-ql/crypto-tls-hostname-verify-disabled",
            "CWE-297",
            "TransportTls",
            "TLS certificate or hostname verification disabled (MITM vulnerability)",
            "error",
        ));
    }

    // 7. Predictable PRNG Seed (CWE-337)
    let predictable_seed = compact_low.contains("random.seed(0)")
        || compact_low.contains("random.seed(42)")
        || compact_low.contains("random.seed(12345)")
        || compact_low.contains("srand(time(null))")
        || compact_low.contains("srand(1)")
        || compact_low.contains("rand.seed(time.now()")
        || compact_low.contains("newrandom(42)");
    if predictable_seed {
        hits.push(CryptoProtocolHit::new(
            "fdai-ql/crypto-predictable-prng-seed",
            "CWE-337",
            "Randomness",
            "Predictable constant or timestamp seed passed to PRNG; use CSPRNG for security tokens",
            "warning",
        ));
    }

    // 8. JWT Algorithm Confusion (mixing symmetric HS256 with asymmetric RS256/ES256, CWE-347)
    let jwt_alg_confusion = (lower.contains("jwt.decode") || lower.contains("jwt.verify"))
        && lower.contains("hs256")
        && (lower.contains("rs256") || lower.contains("es256"));
    if jwt_alg_confusion {
        hits.push(CryptoProtocolHit::new(
            "fdai-ql/crypto-jwt-alg-confusion",
            "CWE-347",
            "JwtVerification",
            "JWT verifier allows both HS256 and RS256/ES256 enabling public-key algorithm confusion",
            "error",
        ));
    }

    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn fake_node() -> EdbNode {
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
    fn detects_all_8_crypto_protocol_classes_with_zero_fp_safe_twins() {
        let cases = [
            ("rsa.generate_private_key(public_exponent=65537, key_size=1024)", "CWE-326"),
            ("pub.encrypt(msg, padding.PKCS1v15())", "CWE-780"),
            ("hashlib.pbkdf2_hmac('sha256', pw, salt=b'fixed_salt', iterations=600000)", "CWE-329"),
            ("bcrypt.gensalt(rounds=4)", "CWE-916"),
            ("ssl.SSLContext(ssl.PROTOCOL_TLSv1)", "CWE-327"),
            ("ctx.check_hostname = False", "CWE-297"),
            ("random.seed(42)", "CWE-337"),
            ("jwt.decode(tok, key, algorithms=['HS256', 'RS256'])", "CWE-347"),
        ];
        for (code, expected_cwe) in cases {
            let n = fake_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_crypto_protocol_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.cwe_id == expected_cwe),
                "expected {expected_cwe} for: {code}"
            );
        }

        let safe_twins = [
            "rsa.generate_private_key(public_exponent=65537, key_size=4096)",
            "pub.encrypt(msg, padding.OAEP(mgf=MGF1(hashes.SHA256())))",
            "hashlib.pbkdf2_hmac('sha256', pw, os.urandom(16), iterations=600000)",
            "bcrypt.gensalt(rounds=12)",
            "ssl.SSLContext(ssl.PROTOCOL_TLSv1_3)",
            "ctx.check_hostname = True",
            "jwt.decode(tok, pub_key, algorithms=['RS256'])",
        ];
        for safe in safe_twins {
            let n = fake_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_crypto_protocol_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

