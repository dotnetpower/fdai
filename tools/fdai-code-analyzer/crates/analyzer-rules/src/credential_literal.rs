// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells a credential value from the text that only names its format.
//!
//! Detectors, validators and error messages hold token prefixes (`"xoxb-"`, `"ghp_"`) and PEM headers.
//! A leaked credential is the prefix together with its secret part.

/// Prefix, minimum length of the secret part, and whether the secret part must hold a digit or an
/// upper-case letter (for prefixes that ordinary identifiers also use).
const TOKEN_PREFIXES: &[(&str, usize, bool)] = &[
    ("sk-ant-api03-", 8, false),
    ("sk-proj-", 8, false),
    ("AKIA", 8, true),
    ("ASIA", 12, true),
    ("ghp_", 8, false),
    ("github_pat_", 10, false),
    ("sk_live_", 8, false),
    ("xoxb-", 8, true),
    ("xoxp-", 8, true),
    ("hf_", 16, true),
    ("AIzaSy", 12, false),
];

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}

/// Whether the code holds a token with its secret part, or a private key with a body.
#[must_use]
pub fn holds_credential(code: &str) -> bool {
    let b = code.as_bytes();
    let token = TOKEN_PREFIXES.iter().any(|(prefix, min, mixed)| {
        code.match_indices(prefix).any(|(at, _)| {
            let rest = &b[at + prefix.len()..];
            let len = rest.iter().position(|c| !is_token_byte(*c)).unwrap_or(rest.len());
            let secret = &rest[..len];
            (at == 0 || !is_token_byte(b[at - 1]) || code[..at].ends_with("\\n"))
                && len >= *min
                && (!mixed || secret.iter().any(|c| c.is_ascii_digit() || c.is_ascii_uppercase()))
        })
    });
    token || holds_private_key(code)
}

fn holds_private_key(code: &str) -> bool {
    code.match_indices("PRIVATE KEY").any(|(at, header)| {
        if !code[..at].trim_end().trim_end_matches(|c: char| c.is_ascii_uppercase() || c == ' ').ends_with("-----")
            || !code[..at].contains("BEGIN")
        {
            return false;
        }
        let mut body = code[at + header.len()..].trim_start_matches('-');
        // A line break in the source or in the literal, with the string joins that some languages need.
        loop {
            let next = body.trim_start_matches(|c: char| c.is_whitespace() || c == '\\');
            let next = next.strip_prefix("n").filter(|_| body.starts_with('\\')).unwrap_or(next);
            if next.len() == body.len() {
                break;
            }
            body = next;
        }
        // The rest of a multi-line literal can lie outside of the snippet.
        body.is_empty() || body.bytes().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/')).count() >= 4
    })
}

/// Whether `key` (as in `AccountKey=`) is followed by a value of at least `min` characters. Text such as
/// `starts_with("accountkey=")` or `"&client_secret=" + secret` holds the name alone.
#[must_use]
pub fn holds_value(code: &str, key: &str, min: usize) -> bool {
    code.match_indices(key).any(|(at, _)| {
        code.as_bytes()[at + key.len()..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'_' | b'-' | b'.' | b'~' | b'%'))
            .count()
            >= min
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_or_header_alone_is_not_a_credential() {
        for code in [
            concat!("lower.starts_with(\"", "ghp_", "\")"),
            concat!("extract_prefixed_token(t, \"", "github_pat_", "\", 30)"),
            concat!("x == \"", "github_pat_", "token\""),
            concat!("return Err(\"bot_token must start with '", "xoxb-", "' (Bot User OAuth Token)\")"),
            concat!("[\"", "AKIA", "\", \"", "sk_live_", "\"]"),
            concat!("text.contains(\"-----BEGIN ", "PRIVATE KEY-----\")"),
            "def get_hf_token():",
            "snapshots.join(\"models--hf_internal\")",
        ] {
            assert!(!holds_credential(code), "{code}");
        }
    }

    #[test]
    fn a_prefix_with_its_secret_part_is_a_credential() {
        for code in [
            concat!("const T: &str = \"", "ghp_", "Zk3b9QmX7tR2vL5nW8yC1dF4gH6jK0pS\";"),
            concat!("STRIPE = \"", "sk_live_", "prod_stripe_key_123\""),
            concat!("const t = '", "xoxb-", "1234567890-abcdef123456';"),
            concat!("KEY=\"-----BEGIN RSA ", "PRIVATE KEY-----\\nMIIEowIBAAKCAQEA\\n\""),
            concat!("KEY = \"-----BEGIN ", "PRIVATE KEY-----\n  MIIEowIBAAKCAQEA\n\""),
            concat!("KEY=\"-----BEGIN RSA ", "PRIVATE KEY-----"),
        ] {
            assert!(holds_credential(code), "{code}");
        }
    }

    #[test]
    fn a_key_counts_with_its_value() {
        assert!(!holds_value("low.find(\"accountkey=\")", "accountkey=", 20));
        assert!(!holds_value("\"&client_secret=\" + ($sec|@uri)", "client_secret=", 10));
        assert!(!holds_value("[\"accountkey=\", \"sharedaccesskey=\"]", "accountkey=", 20));
        let leaked = format!("accountname=a;accountkey={}==", "k9".repeat(20));
        assert!(holds_value(&leaked, "accountkey=", 20));
        assert!(holds_value("client_secret=\"a8f~q2.z91kkd\"", "client_secret=\"", 10));
    }
}
