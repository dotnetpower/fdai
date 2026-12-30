// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise Identity, IAM, Directory & Federated Auth Security Module (`identity_iam_federation_security`).
//! Covers OIDC/JWKS, WebAuthn/Passkey, LDAP/Kerberos, SCIM, Entra ID/RBAC, Session Rotation, MFA & Secret Redaction.
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Enterprise Identity / IAM / Federation finding emitted by `identity_iam_federation_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdentityIamHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub iam_domain: String,
    pub title: String,
    pub severity: String,
    pub requires_redaction: bool,
}

impl IdentityIamHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        iam_domain: &str,
        title: &str,
        severity: &str,
        requires_redaction: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            iam_domain: iam_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            requires_redaction,
        }
    }
}

/// Evaluates an EDB node against 10 Enterprise Identity, IAM, Directory, OIDC, WebAuthn & MFA rules.
#[must_use]
pub fn evaluate_identity_iam_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<IdentityIamHit> {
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

    // 1. Cleartext LDAP or Anonymous LDAP Bind (CWE-319 / CWE-287)
    if (lower.contains("ldap://")
        && !lower.contains("ldaps://")
        && !lower.contains("localhost")
        && !lower.contains("127.0.0.1"))
        || compact_low.contains("simple_bind_s(\"\",\"\")")
        || compact_low.contains("simple_bind_s('','')")
        || compact_low.contains("anonymous_bind=true")
    {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-ldap-anonymous-or-cleartext",
            "CWE-319",
            "Directory-LDAP",
            "LDAP directory uses cleartext ldap:// on remote host or anonymous bind; enforce ldaps://",
            "error",
            false,
        ));
    }

    // 2. OIDC ID Token Claim/JWKS Verification Disabled (CWE-347)
    if compact_low.contains("verify_aud=false")
        || compact_low.contains("verify_aud:false")
        || compact_low.contains("verify_iss=false")
        || compact_low.contains("verify_nonce=false")
        || compact_low.contains("skip_jwks_verify=true")
    {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-oidc-unverified-id-token",
            "CWE-347",
            "OIDC-Federation",
            "OIDC ID token verification disables audience, issuer, nonce, or JWKS signature checks",
            "error",
            false,
        ));
    }

    // 3. WebAuthn / Passkey Discouraged User Verification or Origin Bypass (CWE-287)
    if compact_low.contains("userverification:\"discouraged\"")
        || compact_low.contains("userverification:'discouraged'")
        || compact_low.contains("requireuserverification=false")
        || compact_low.contains("skip_attestation_origin=true")
    {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-webauthn-weak-uv",
            "CWE-287",
            "WebAuthn-Passkey",
            "WebAuthn/Passkey disables userVerification or skips relying-party origin check",
            "warning",
            false,
        ));
    }

    // 4. SCIM Provisioning Endpoint Without Bearer Authentication (CWE-306)
    if lower.contains("/scim/v2/")
        && (compact_low.contains("auth=none")
            || compact_low.contains("skip_bearer_check=true")
            || compact_low.contains("require_auth=false"))
    {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-scim-unauth-provisioning",
            "CWE-306",
            "SCIM-Lifecycle",
            "SCIM v2 identity provisioning route disables bearer token authentication",
            "error",
            false,
        ));
    }

    // 5. Kerberos RC4-HMAC / DES Encryption Downgrade (Kerberoasting, CWE-327)
    if lower.contains("rc4-hmac") || lower.contains("des-cbc-crc") || lower.contains("des-cbc-md5") {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-kerberos-rc4-downgrade",
            "CWE-327",
            "Kerberos-AD",
            "Kerberos allows deprecated RC4-HMAC or DES encryption types vulnerable to Kerberoasting",
            "error",
            false,
        ));
    }

    // 6. Entra ID / Directory Overprivileged Tenant-Wide App Role + Public Client (CWE-269)
    if (lower.contains("rolemanagement.readwrite.directory") || lower.contains("application.readwrite.all"))
        && (compact_low.contains("allow_public_client=true")
            || compact_low.contains("allowpublicclient:true")
            || lower.contains("wildcard"))
    {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-entra-overprivileged-app-role",
            "CWE-269",
            "Entra-RBAC",
            "Entra ID app combines tenant-wide privileged directory role with public client flow",
            "error",
            false,
        ));
    }

    // 7. Session Fixation (Disabled Session ID Rotation After Login, CWE-384)
    if compact_low.contains("rotate_session=false")
        || compact_low.contains("regenerate_session=false")
        || compact_low.contains("regenerate_session:false")
    {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-session-no-rotation",
            "CWE-384",
            "Session-Lifecycle",
            "Authentication handler disables session identifier rotation on login (session fixation)",
            "error",
            false,
        ));
    }

    // 8. MFA Bypass Backdoor Flag (CWE-288)
    if compact_low.contains("bypass_mfa=true")
        || compact_low.contains("bypass_mfa:true")
        || compact_low.contains("skip_mfa_check=true")
        || compact_low.contains("mfa_required=false")
    {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-mfa-bypass-backdoor",
            "CWE-288",
            "MFA-Assurance",
            "Authentication flow enables MFA bypass flag (bypass_mfa / skip_mfa_check / mfa_required=False)",
            "error",
            false,
        ));
    }

    // 9. Non-Expiring or Multi-Year Service Principal Credential (CWE-613)
    if compact_low.contains("never_expire_secret=true")
        || compact_low.contains("secret_ttl_days=3650")
        || compact_low.contains("token_max_age=none")
    {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-long-lived-sp-credential",
            "CWE-613",
            "Credential-Hygiene",
            "Service principal credential configured with non-expiring or 10-year TTL; use Federated Workload Identity",
            "warning",
            false,
        ));
    }

    // 10. Hardcoded Entra / OIDC `client_secret` Literal (Strictly Redacted!, CWE-798)
    let has_client_secret_lit = (compact_low.contains("client_secret=\"")
        || compact_low.contains("client_secret='")
        || compact_low.contains("client_secret:\"")
        || compact_low.contains("client_secret:'"))
        && raw_snip.len() >= 34
        && ["client_secret=\"", "client_secret='", "client_secret:\"", "client_secret:'"]
            .iter()
            .any(|k| crate::credential_literal::holds_value(compact_low, k, 10))
        && !lower.contains("example")
        && !lower.contains("placeholder")
        && !lower.contains("redacted")
        && !lower.contains("os.environ")
        && !lower.contains("env::var")
        && !lower.contains("process.env");
    if has_client_secret_lit {
        hits.push(IdentityIamHit::new(
            "fdai-ql/iam-hardcoded-client-secret",
            "CWE-798",
            "Entra-OIDC-Secret",
            "Hardcoded OIDC/Entra client_secret literal detected in source (redacted)",
            "error",
            true,
        ));
    }

    hits
}

/// Returns the 6 Enterprise Identity & IAM Federation domains covered by FDAI.
#[must_use]
pub fn identity_iam_coverage() -> &'static [&'static str] {
    &[
        "OIDC-JWKS-FEDERATION",
        "WEBAUTHN-PASSKEY",
        "LDAP-KERBEROS-DIRECTORY",
        "SCIM-PROVISIONING",
        "ENTRA-RBAC-HYGIENE",
        "SESSION-MFA-ASSURANCE",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn iam_node() -> EdbNode {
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
    fn covers_all_10_identity_iam_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(identity_iam_coverage().len(), 6);
        let fake_cs = concat!("client_secret = '", "8Q~SecretEntraValue99887766554433", "'");
        let cases = [
            ("ldap.initialize('ldap://dc01.corp.internal:389')", "fdai-ql/iam-ldap-anonymous-or-cleartext", false),
            ("oidc.decode_id_token(tok, verify_aud=False)", "fdai-ql/iam-oidc-unverified-id-token", false),
            ("webauthn({ userVerification: 'discouraged' })", "fdai-ql/iam-webauthn-weak-uv", false),
            ("router.post('/scim/v2/Users', auth=None)", "fdai-ql/iam-scim-unauth-provisioning", false),
            ("permitted_enctypes = rc4-hmac", "fdai-ql/iam-kerberos-rc4-downgrade", false),
            ("manifest(scope='RoleManagement.ReadWrite.Directory', allow_public_client=True)", "fdai-ql/iam-entra-overprivileged-app-role", false),
            ("login_user(user, rotate_session=False)", "fdai-ql/iam-session-no-rotation", false),
            ("auth_cfg(bypass_mfa=True)", "fdai-ql/iam-mfa-bypass-backdoor", false),
            ("create_sp_secret(never_expire_secret=True)", "fdai-ql/iam-long-lived-sp-credential", false),
            (fake_cs, "fdai-ql/iam-hardcoded-client-secret", true),
        ];
        for (code, expected, expect_redact) in cases {
            let n = iam_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_identity_iam_node(&n, code, &low, &compact);
            let m = hits.iter().find(|h| h.rule_id == expected);
            assert!(m.is_some(), "expected {expected} for: {code}");
            assert_eq!(m.map(|h| h.requires_redaction), Some(expect_redact));
        }

        let safe_twins = [
            "ldap.initialize('ldaps://dc01.corp.internal:636')",
            "oidc.decode_id_token(tok, verify_aud=True, verify_iss=True)",
            "webauthn({ userVerification: 'required' })",
            "permitted_enctypes = aes256-cts-hmac-sha1-96",
            "auth_cfg(bypass_mfa=False)",
        ];
        for safe in safe_twins {
            let n = iam_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_identity_iam_node(&n, safe, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

