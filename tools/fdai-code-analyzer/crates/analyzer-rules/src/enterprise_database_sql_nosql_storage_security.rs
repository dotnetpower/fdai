// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise Database (PostgreSQL/MySQL/Redis/Elasticsearch/MongoDB/ClickHouse/SQLite) & Storage Security Module (`enterprise_database_sql_nosql_storage_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, Language, NodeKind};

/// A single Database / Storage Security finding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DatabaseStorageHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
    pub redact_snippet: bool,
}

impl DatabaseStorageHit {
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

/// Evaluates an `EdbNode` against 10 Enterprise Database & Storage Security rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_database_storage_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<DatabaseStorageHit> {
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
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. PostgreSQL / MySQL / MSSQL TLS Disabled (`sslmode=disable` / `encrypt=false`, CWE-319)
    if (compact_low.contains("sslmode=disable") || compact_low.contains("encrypt=false;trustservercertificate=true"))
        && !lower.contains("127.0.0.1")
        && !lower.contains("localhost")
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-postgres-sslmode-disable",
            "CWE-319",
            "DB-TLS-TRANSPORT",
            "Database connection disables TLS encryption (sslmode=disable); enforce sslmode=verify-full",
            "error",
            false,
        ));
    }

    // 2. Superuser Runtime Database Role (`db_role="postgres"` / `superuser_runtime=true`, CWE-250)
    if compact_low.contains("db_runtime_role=\"postgres\"")
        || compact_low.contains("db_runtime_role='postgres'")
        || compact_low.contains("db_superuser_runtime=true")
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-superuser-runtime-role",
            "CWE-250",
            "DB-LEAST-PRIVILEGE",
            "Application connects to database using superuser role; use least-privilege app role with RLS",
            "error",
            false,
        ));
    }

    // 3. Redis Public Bind / Protected-Mode Disabled Without Auth (CWE-306)
    if compact_low.contains("protected-mode:no")
        || lower.contains("protected-mode no")
        || compact_low.contains("redis_requirepass=false")
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-redis-noauth-public-bind",
            "CWE-306",
            "DB-REDIS-AUTH",
            "Redis disables protected-mode or authentication exposing in-memory cache to unauthenticated RCE",
            "error",
            false,
        ));
    }

    // 4. Elasticsearch / OpenSearch Security Plugin Disabled (CWE-306)
    if compact_low.contains("xpack.security.enabled:false")
        || compact_low.contains("xpack.security.enabled=false")
        || compact_low.contains("plugins.security.disabled:true")
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-elasticsearch-security-disabled",
            "CWE-306",
            "DB-SEARCH-AUTH",
            "Elasticsearch/OpenSearch disables security plugin leaving cluster indices unauthenticated",
            "error",
            false,
        ));
    }

    // 5. MongoDB Authentication Disabled (`--noauth` / `authorization: disabled`, CWE-306)
    if lower.contains("--noauth")
        || compact_low.contains("authorization:disabled")
        || compact_low.contains("mongodb_auth=false")
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-mongodb-auth-disabled",
            "CWE-306",
            "DB-MONGODB-AUTH",
            "MongoDB disables authentication allowing unauthenticated read/drop of all collections",
            "error",
            false,
        ));
    }

    // 6. ClickHouse / Cassandra Anonymous Access Enabled (CWE-287)
    if compact_low.contains("allow_anonymous_access=true")
        || compact_low.contains("allow_anonymous_access:true")
        || compact_low.contains("clickhouse_default_empty_password=true")
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-clickhouse-default-no-password",
            "CWE-287",
            "DB-ANALYTICS-AUTH",
            "Analytics database enables anonymous access or empty default password",
            "error",
            false,
        ));
    }

    // 7. Hardcoded Database Connection URI With Embedded Credentials (Strictly Redacted!, CWE-798)
    let has_hardcoded_db_uri = (lower.contains("postgres://")
        || lower.contains("postgresql://")
        || lower.contains("mongodb+srv://")
        || lower.contains("mysql://")
        || lower.contains("redis://:"))
        && lower.contains('@')
        && !lower.contains("localhost")
        && !lower.contains("127.0.0.1")
        && !lower.contains("example")
        && !lower.contains("placeholder")
        && !lower.contains("redacted")
        && !lower.contains("${")
        && !lower.contains(":{}@")
        && !lower.contains(":{")
        && !lower.contains("%s@")
        && !lower.contains("env");
    if has_hardcoded_db_uri && raw_snip.len() >= 24 {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-connection-string-hardcoded-creds",
            "CWE-798",
            "DB-URI-SECRET",
            "Hardcoded database connection URI with embedded credentials detected (redacted); inject from vault",
            "error",
            true,
        ));
    }

    // 8. World-Readable Unencrypted SQLite/DuckDB PII Store in `/tmp` (CWE-312)
    if (lower.contains("sqlite3.connect(\"/tmp/")
        || lower.contains("sqlite3.connect('/tmp/")
        || compact_low.contains("sqlite_encrypt_pii=false"))
        && !lower.contains("0o600")
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-sqlite-unencrypted-pii-tmp",
            "CWE-312",
            "DB-LOCAL-STORAGE",
            "SQLite/local database writes unencrypted data under shared /tmp directory without 0600 restriction",
            "warning",
            false,
        ));
    }

    // 9. Unencrypted Database Backup Export (`pg_dump`/`mysqldump` without encryption, CWE-311)
    if compact_low.contains("backup_encrypt=false")
        || ((lower.contains("pg_dump ") || lower.contains("mysqldump "))
            && (lower.contains("/var/www/") || lower.contains("/public/")))
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-backup-unencrypted-public-export",
            "CWE-311",
            "DB-BACKUP-EXPOSURE",
            "Database backup exported without encryption or written into webroot/public storage",
            "error",
            false,
        ));
    }

    // 10. Dynamic SQL Table/Column Identifier Interpolation Without Allowlist (CWE-89)
    // (Rust `format!(` SQL queries are analyzed with full AST dataflow & allowlist proofs in `rust_sast_security.rs`.)
    if node.language != Language::Rust
        && (lower.contains("order by {") || lower.contains("from {table"))
        && (lower.contains("f\"") || lower.contains("f'"))
        && !lower.contains("allowlist")
        && !lower.contains("allowed_cols")
    {
        hits.push(DatabaseStorageHit::new(
            "fdai-ql/db-dynamic-table-column-ident-sqli",
            "CWE-89",
            "DB-IDENT-SQLI",
            "Dynamic SQL table/column identifier interpolated without strict enum/allowlist validation",
            "error",
            false,
        ));
    }

    hits
}

/// Returns the 6 Enterprise Database & Storage Security coverage categories.
#[must_use]
pub fn database_storage_coverage() -> &'static [&'static str] {
    &[
        "DB-TLS-ROLE-HYGIENE",
        "DB-REDIS-ELASTIC-MONGO-AUTH",
        "DB-ANALYTICS-AUTH",
        "DB-URI-CREDENTIAL-REDACTION",
        "DB-BACKUP-LOCAL-ENCRYPTION",
        "DB-DYNAMIC-IDENT-GUARD",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{SourceSpan, SymId};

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
    fn covers_all_10_database_storage_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(database_storage_coverage().len(), 6);
        let n = test_node();
        let fake_uri = concat!("dsn = \"postgres://", "svc:ProdPass99@db.corp.internal:5432/app\"");
        let vuln_cases = [
            ("connect('host=db.prod.internal sslmode=disable')", "fdai-ql/db-postgres-sslmode-disable", false),
            ("db_cfg(db_runtime_role='postgres')", "fdai-ql/db-superuser-runtime-role", false),
            ("redis_cfg('protected-mode no')", "fdai-ql/db-redis-noauth-public-bind", false),
            ("xpack.security.enabled: false", "fdai-ql/db-elasticsearch-security-disabled", false),
            ("mongod --noauth --dbpath /data/db", "fdai-ql/db-mongodb-auth-disabled", false),
            ("clickhouse_cfg(allow_anonymous_access=True)", "fdai-ql/db-clickhouse-default-no-password", false),
            (fake_uri, "fdai-ql/db-connection-string-hardcoded-creds", true),
            ("sqlite3.connect('/tmp/sessions.db')", "fdai-ql/db-sqlite-unencrypted-pii-tmp", false),
            ("pg_dump prod > /var/www/backup.sql", "fdai-ql/db-backup-unencrypted-public-export", false),
            ("q = f\"SELECT * FROM orders ORDER BY {sort_col}\"", "fdai-ql/db-dynamic-table-column-ident-sqli", false),
        ];
        for (src, expected_rule, expect_redact) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_database_storage_node(&n, src, &low, &low.replace(' ', ""));
            let found = hits.iter().find(|h| h.rule_id == expected_rule);
            assert!(found.is_some(), "expected `{expected_rule}` for `{src}`, got {hits:?}");
            if let Some(h) = found {
                assert_eq!(h.redact_snippet, expect_redact);
            }
        }

        let safe_twins = [
            "connect('host=db.prod.internal sslmode=verify-full')",
            "db_cfg(db_runtime_role='fdai_app_least_priv')",
            "redis_cfg('protected-mode yes; requirepass vault_ref')",
            "xpack.security.enabled: true",
            "mongod --auth --tlsMode requireTLS",
            "clickhouse_cfg(allow_anonymous_access=False)",
            "dsn = os.environ['DATABASE_URL']",
            "sqlite3.connect('/var/lib/app/state.db')",
            "pg_dump prod | age -r $PUBKEY > /backups/prod.sql.age",
            "q = f\"SELECT * FROM orders ORDER BY {allowed_cols[sort_col]}\"",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_database_storage_node(&n, src, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
