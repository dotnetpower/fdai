// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! DevSecOps Policy-as-Code (OPA/Rego), Secret Vault & Database Internals Security Module (`policy_vault_database_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Policy-as-Code / Vault / Database Internals finding emitted by `policy_vault_database_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PolicyVaultDatabaseHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub governance_domain: String,
    pub title: String,
    pub severity: String,
    pub requires_redaction: bool,
}

impl PolicyVaultDatabaseHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        governance_domain: &str,
        title: &str,
        severity: &str,
        requires_redaction: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            governance_domain: governance_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            requires_redaction,
        }
    }
}

/// Evaluates an EDB node against 10 OPA/Rego, HashiCorp Vault, PostgreSQL/MySQL/SQLite & Backup rules.
#[must_use]
pub fn evaluate_policy_vault_db_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<PolicyVaultDatabaseHit> {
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

    // 1. PostgreSQL `sslmode=disable` (on remote DSN) or `GRANT ALL ... TO PUBLIC` (CWE-287 / CWE-319)
    if (compact_low.contains("sslmode=disable")
        && !lower.contains("127.0.0.1")
        && !lower.contains("localhost"))
        || lower.contains("grant all privileges on all tables to public")
    {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/db-postgres-insecure-ssl-or-public-grant",
            "CWE-287",
            "PostgreSQL",
            "PostgreSQL remote connection disables TLS (sslmode=disable) or grants ALL to PUBLIC",
            "error",
            false,
        ));
    }

    // 2. MySQL `allowLoadLocalInfile=true` / `local_infile=1` Client File Read (CWE-200)
    if compact_low.contains("allowloadlocalinfile=true")
        || compact_low.contains("local_infile=1")
        || compact_low.contains("local_infile=true")
    {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/db-mysql-local-infile-enabled",
            "CWE-200",
            "MySQL",
            "MySQL driver enables LOAD DATA LOCAL INFILE allowing malicious server arbitrary client file read",
            "error",
            false,
        ));
    }

    // 3. SQLite `enable_load_extension(True)` Arbitrary Native Extension RCE (CWE-94)
    if compact_low.contains("enable_load_extension(true)") || lower.contains("sqlite3_enable_load_extension") {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/db-sqlite-load-extension",
            "CWE-94",
            "SQLite",
            "SQLite enables dynamic native extension loading (RCE risk if SQL is reachable)",
            "error",
            false,
        ));
    }

    // 4. Unencrypted Database Backup / World-Readable `/tmp` Dump (CWE-311)
    if (lower.contains("pg_dump") || lower.contains("mysqldump") || lower.contains("backup_db("))
        && (compact_low.contains("encrypt=false") || lower.contains("/tmp/"))
        && !lower.contains("gpg")
        && !lower.contains("kms")
    {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/db-unencrypted-backup-dump",
            "CWE-311",
            "Backup-Security",
            "Database backup written unencrypted or into shared /tmp directory",
            "error",
            false,
        ));
    }

    // 5. HashiCorp Vault `-dev` Mode, `VAULT_SKIP_VERIFY=true`, or Hardcoded `hvs.` Token (Redacted!, CWE-798)
    let has_hvs_token = raw_snip.contains("hvs.")
        && raw_snip.len() >= 28
        && !lower.contains("example")
        && !lower.contains("redacted");
    let vault_insecure = lower.contains("vault server -dev")
        || compact_low.contains("vault_skip_verify=true")
        || compact_low.contains("vault_skip_verify=1");
    if has_hvs_token || vault_insecure {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/vault-dev-mode-or-token-literal",
            "CWE-798",
            "Secret-Vault",
            "HashiCorp Vault runs in -dev mode, skips TLS verify, or embeds hardcoded hvs.* token (redacted)",
            "error",
            has_hvs_token,
        ));
    }

    // 6. OPA / Rego Fail-Open `default allow = true` Policy Violation (CWE-636)
    if compact_low.contains("defaultallow=true") || compact_low.contains("defaultallow:=true") {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/opa-rego-default-allow-true",
            "CWE-636",
            "OPA-Rego",
            "OPA/Rego authorization policy sets default allow = true violating Fail-Closed default-deny",
            "error",
            false,
        ));
    }

    // 7. Kubernetes Security Admission Webhook `failurePolicy: Ignore` (CWE-636)
    if compact_low.contains("failurepolicy:ignore") {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/policy-admission-failure-ignore",
            "CWE-636",
            "Admission-Webhook",
            "Kubernetes ValidatingWebhook sets failurePolicy: Ignore failing open on policy engine outages",
            "error",
            false,
        ));
    }

    // 8. PostgreSQL Row-Level Security Disabled or `BYPASSRLS` Granted (CWE-284)
    if lower.contains("disable row level security") || lower.contains(" bypassrls") || compact_low.contains("alterrole") && lower.contains("bypassrls") {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/db-rls-disabled-or-bypassrls",
            "CWE-284",
            "PostgreSQL-RLS",
            "PostgreSQL disables Row-Level Security or grants BYPASSRLS breaking multi-tenant isolation",
            "error",
            false,
        ));
    }

    // 9. Multi-Statement Stacked Queries or Emulated Prepares Enabled (CWE-89)
    if compact_low.contains("multistatements:true")
        || compact_low.contains("multiple_statements=true")
        || compact_low.contains("attr_emulate_prepares=>true")
    {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/db-multistatement-stacked-sqli",
            "CWE-89",
            "DB-Driver",
            "Database driver enables multiStatements or emulated prepares widening SQL injection impact",
            "warning",
            false,
        ));
    }

    // 10. Secret Broker Disabling Dynamic Credential Revocation (CWE-672)
    if compact_low.contains("revoke_on_exit=false")
        || compact_low.contains("auto_revoke=false")
        || compact_low.contains("cache_secrets_forever=true")
    {
        hits.push(PolicyVaultDatabaseHit::new(
            "fdai-ql/vault-lease-revocation-disabled",
            "CWE-672",
            "Secret-Lifecycle",
            "Dynamic secret broker disables lease revocation or caches credentials indefinitely",
            "warning",
            false,
        ));
    }

    hits
}

/// Returns the 6 Policy-as-Code, Secret Vault & Database Security domains covered by FDAI.
#[must_use]
pub fn policy_vault_db_coverage() -> &'static [&'static str] {
    &[
        "OPA-REGO-FAIL-CLOSED",
        "VAULT-SECRET-CUSTODY",
        "POSTGRES-RLS-TLS",
        "MYSQL-SQLITE-DRIVERS",
        "BACKUP-ENCRYPTION",
        "ADMISSION-FAIL-CLOSED",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn pv_node() -> EdbNode {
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
    fn covers_all_10_policy_vault_database_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(policy_vault_db_coverage().len(), 6);
        let fake_hvs = concat!("vault_token = '", "hvs.", "CAESIJ8901234567890abcdef1234'");
        let cases = [
            ("connect('postgres://db.prod:5432/app?sslmode=disable')", "fdai-ql/db-postgres-insecure-ssl-or-public-grant", false),
            ("mysql.connect(host='db', allowLoadLocalInfile=True)", "fdai-ql/db-mysql-local-infile-enabled", false),
            ("conn.enable_load_extension(True)", "fdai-ql/db-sqlite-load-extension", false),
            ("backup_db(dsn, '/tmp/prod.sql', encrypt=False)", "fdai-ql/db-unencrypted-backup-dump", false),
            (fake_hvs, "fdai-ql/vault-dev-mode-or-token-literal", true),
            ("default allow := true", "fdai-ql/opa-rego-default-allow-true", false),
            ("failurePolicy: Ignore", "fdai-ql/policy-admission-failure-ignore", false),
            ("ALTER TABLE tenants DISABLE ROW LEVEL SECURITY", "fdai-ql/db-rls-disabled-or-bypassrls", false),
            ("mysql.createConnection({ multipleStatements: true, multiStatements: true })", "fdai-ql/db-multistatement-stacked-sqli", false),
            ("VaultClient(auto_revoke=False)", "fdai-ql/vault-lease-revocation-disabled", false),
        ];
        for (code, expected, expect_redact) in cases {
            let n = pv_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_policy_vault_db_node(&n, code, &low, &compact);
            let m = hits.iter().find(|h| h.rule_id == expected);
            assert!(m.is_some(), "expected {expected} for: {code}");
            assert_eq!(m.map(|h| h.requires_redaction), Some(expect_redact));
        }

        let safe_twins = [
            "connect('postgres://db.prod:5432/app?sslmode=require')",
            "connect('postgres://127.0.0.1:5432/app?sslmode=disable')",
            "default allow := false",
            "failurePolicy: Fail",
            "ALTER TABLE tenants ENABLE ROW LEVEL SECURITY",
            "VaultClient(auto_revoke=True)",
        ];
        for safe in safe_twins {
            let n = pv_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_policy_vault_db_node(&n, safe, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

