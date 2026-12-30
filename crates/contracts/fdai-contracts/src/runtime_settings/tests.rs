// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn spec(name: &str) -> &'static SettingSpec {
    catalog().get(name).expect("registered")
}

#[test]
fn registry_parses_and_every_editable_entry_is_complete() {
    let parsed = RuntimeSettingsCatalog::from_json(RAW_CATALOG_JSON).expect("registry JSON");
    let groups: BTreeSet<&str> = parsed.groups.iter().map(|g| g.id.as_str()).collect();
    for entry in &parsed.variables {
        match entry.class {
            SettingClass::Setting | SettingClass::Secret => {
                assert!(groups.contains(entry.group.as_deref().unwrap_or_default()), "{}", entry.name);
                assert!(!entry.label_ko.is_empty() && !entry.label_en.is_empty(), "{}", entry.name);
                assert_eq!(entry.help_ko.is_empty(), entry.help_en.is_empty(), "{}", entry.name);
                assert!(entry.apply.is_some() && !entry.services.is_empty(), "{}", entry.name);
                let secret_kind = matches!(
                    entry.kind,
                    SettingKind::Secret | SettingKind::SecretUrl | SettingKind::SecretJson
                );
                assert_eq!(entry.is_secret(), secret_kind, "{}", entry.name);
                if entry.kind == SettingKind::Enum {
                    assert!(!entry.options.is_empty(), "{}", entry.name);
                }
                if let Some(default) = entry.default.as_deref().filter(|d| !d.is_empty()) {
                    assert!(normalize_value(entry, default).is_ok(), "{}", entry.name);
                }
            }
            SettingClass::Managed => assert!(entry.panel.is_some(), "{}", entry.name),
            SettingClass::Status => assert!(groups.contains(entry.group.as_deref().unwrap_or_default())),
            SettingClass::Deployment => assert!(entry.reason.is_some(), "{}", entry.name),
            SettingClass::Reference => {}
        }
    }
}

#[test]
fn values_are_checked_against_their_kind() {
    for (name, good, stored) in [
        ("FDAI_PANTHEON_LOOP_ENABLED", "ON", "true"),
        ("FDAI_PANTHEON_SCAN_INTERVAL_SECS", " 60 ", "60"),
        ("AZURE_OPENAI_ENDPOINT", "https://ai.example.com/", "https://ai.example.com"),
        ("FDAI_PG_ALLOWED_CIDRS", "10.0.0.0/24; 10.0.0.0/24, ::1", "10.0.0.0/24,::1"),
        ("FDAI_PRIVATE_ALLOWED_DOMAINS", ".corp.example.com", ".corp.example.com"),
        ("FDAI_ALERT_EMAIL_TO", "a@example.com b@example.com", "a@example.com,b@example.com"),
        ("FDAI_SMTP_TLS_MODE", "PLAIN", "plain"),
        ("FDAI_TELEGRAM_CHAT_ID", " -1001234567890 ", "-1001234567890"),
        ("FDAI_MANDATORY_POLICY_JSON", "{\"a\":1}", "{\"a\":1}"),
    ] {
        assert_eq!(normalize_value(spec(name), good).as_deref(), Ok(stored), "{name}");
    }
    for (name, bad) in [
        ("FDAI_PANTHEON_LOOP_ENABLED", "maybe"),
        ("FDAI_PANTHEON_SCAN_INTERVAL_SECS", "5"),
        ("FDAI_PANTHEON_SCAN_INTERVAL_SECS", "601"),
        ("AZURE_OPENAI_ENDPOINT", "http://ai.example.com"),
        ("AZURE_OPENAI_ENDPOINT", "https://user:pw@ai.example.com"),
        ("AZURE_OPENAI_ENDPOINT", "https://"),
        ("FDAI_PG_ALLOWED_CIDRS", "10.0.0.0/33"),
        ("FDAI_PROD_SUBSCRIPTIONS", "not-a-guid"),
        ("FDAI_ALERT_EMAIL_TO", "a@example.com\r\nBcc: b@example.com"),
        ("FDAI_SLACK_BOT_TOKEN", "xapp-000000000000"),
        ("FDAI_TELEGRAM_BOT_TOKEN", "xoxb-000000000000"),
        ("FDAI_TELEGRAM_CHAT_ID", "https://t.me/ops"),
        ("FDAI_MANDATORY_POLICY_JSON", "[1]"),
        ("FDAI_SMTP_HOST", ""),
    ] {
        assert!(normalize_value(spec(name), bad).is_err(), "{name} accepted {bad:?}");
    }
}

#[test]
fn a_saved_value_cannot_start_outbound_traffic_outside_a_deployment() {
    let webhook = spec("FDAI_ALERT_WEBHOOK_URL");
    let url = "https://hooks.example.com/x";
    let off = Some(LockReason::OutboundOffOutsideDeployment);
    assert_eq!(lock_reason(webhook, url, None, None, false), off);
    assert_eq!(lock_reason(webhook, url, Some(" "), None, false), off);
    assert_eq!(lock_reason(webhook, url, Some("https://old.example.com"), None, false), None);
    assert_eq!(lock_reason(webhook, url, None, None, true), None);

    let auto = spec("FDAI_NARRATOR_AUTO_SELECT");
    assert_eq!(lock_reason(auto, "true", Some("0"), None, false), off);
    assert_eq!(lock_reason(auto, "false", None, None, false), None);
}

#[test]
fn a_deployment_can_lock_names() {
    let entry = spec("FDAI_PANTHEON_LOOP_ENABLED");
    let locked = Some(LockReason::LockedByDeployment);
    assert_eq!(lock_reason(entry, "false", None, Some("X, FDAI_PANTHEON_LOOP_ENABLED"), true), locked);
    assert_eq!(lock_reason(entry, "false", None, Some("*"), true), locked);
    assert_eq!(lock_reason(entry, "false", None, Some("X"), true), None);
}

// One test owns the process-wide saved values, because tests run in parallel.
#[test]
fn saved_values_win_and_unusable_rows_are_dropped() {
    let accepted = install_saved_values([
        (String::from("FDAI_ONTOLOGY_HOT_DAYS"), String::from("9")),
        (String::from("FDAI_ONTOLOGY_WARM_DAYS"), String::from("9999")),
        (String::from("FDAI_DATABASE_URL"), String::from("postgres://other")),
        (String::from("FDAI_ALLOW_PRIVATE_SITE_PROBES"), String::from("true")),
        (String::from("FDAI_NOT_REGISTERED"), String::from("x")),
    ]);
    assert_eq!(accepted, 1);
    assert_eq!(var("FDAI_ONTOLOGY_HOT_DAYS").as_deref(), Ok("9"));
    assert_eq!(var("FDAI_ONTOLOGY_WARM_DAYS").ok(), std::env::var("FDAI_ONTOLOGY_WARM_DAYS").ok());
    assert_eq!(var("FDAI_NOT_REGISTERED"), Err(VarError::NotPresent));

    install_saved_values([]);
    assert_eq!(var("FDAI_ONTOLOGY_HOT_DAYS").ok(), std::env::var("FDAI_ONTOLOGY_HOT_DAYS").ok());
}

#[test]
fn secret_object_names_fit_key_vault() {
    for entry in catalog().editable().filter(|entry| entry.is_secret()) {
        let object = secret_object_name(&entry.name);
        assert!(object.len() <= 127 && object.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }
}

/// Reads built from an agent name: `FDAI_STEWARD_<AGENT>`.
const DYNAMIC_PREFIXES: [&str; 1] = ["FDAI_STEWARD_"];

struct EnvRead {
    name: String,
    direct: bool,
    at: String,
}

#[test]
fn every_environment_variable_in_the_services_is_registered() {
    let missing: BTreeSet<String> = env_reads()
        .into_iter()
        .filter(|read| catalog().get(&read.name).is_none())
        .filter(|read| !DYNAMIC_PREFIXES.iter().any(|prefix| read.name.starts_with(prefix)))
        .map(|read| format!("{} at {}", read.name, read.at))
        .collect();
    assert!(
        missing.is_empty(),
        "Add these to config/runtime-settings-catalog.json and choose a class: {missing:#?}"
    );
}

#[test]
fn menu_settings_are_never_read_past_the_saved_value() {
    // The scanner is a separate program without this crate; the console passes the saved values on.
    let bypassed: BTreeSet<String> = env_reads()
        .into_iter()
        .filter(|read| read.direct && !read.at.starts_with("tools/"))
        .filter(|read| catalog().get(&read.name).is_some_and(SettingSpec::is_editable))
        .map(|read| format!("{} at {}", read.name, read.at))
        .collect();
    assert!(bypassed.is_empty(), "Read these with runtime_settings::var: {bypassed:#?}");
}

fn env_reads() -> Vec<EnvRead> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = Vec::new();
    for dir in ["console_rs/src", "services_rs", "crates", "tools/fdai-code-analyzer"] {
        collect_rust_files(&root.join(dir), &mut files);
    }
    assert!(files.len() > 200, "source tree not found");
    let mut reads = Vec::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let shown = path.strip_prefix(&root).unwrap_or(&path).display().to_string();
        let code = text.split("\n#[cfg(test)]\nmod ").next().unwrap_or_default();
        // `env::var` covers `std::env::var`, `env::var_os` and the shared lookup.
        for (marker, direct) in [
            ("env::var(", true),
            ("env::var_os(", true),
            ("runtime_settings::var(", false),
            ("env_var_console(", false),
            ("read_trimmed_env(", false),
            ("parse_csv_env(", false),
            ("env_bool(", false),
            ("env_u64(", false),
            ("lookup(", false),
        ] {
            for (at, _) in code.match_indices(marker) {
                let Some(name) = leading_literal(&code[at + marker.len()..]) else { continue };
                let line = code[..at].matches('\n').count() + 1;
                reads.push(EnvRead { name, direct, at: format!("{shown}:{line}") });
            }
        }
    }
    assert!(reads.len() > 300, "environment reads not found");
    reads
}

fn leading_literal(rest: &str) -> Option<String> {
    let name = rest.trim_start().strip_prefix('"')?.split('"').next()?;
    let is_name = name.len() > 3
        && name.contains('_')
        && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    is_name.then(|| name.to_string())
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            // `migrated` is generated code that no service runs.
            if !matches!(name.as_str(), "target" | "migrated" | "tests" | "node_modules") {
                collect_rust_files(&path, out);
            }
        } else if name.ends_with(".rs") && !name.contains("test") {
            out.push(path);
        }
    }
}

#[test]
fn a_service_on_a_copy_of_the_database_uses_no_channel() {
    let off = |name: &str, dsn: &str| super::channel_is_off(name, Some(dsn), false, false);
    let token = "FDAI_TELEGRAM_BOT_TOKEN";
    for copy in ["postgresql://u:p@127.0.0.1:55439/fdai", "postgresql+psycopg://u@localhost:5432/fdai2?sslmode=disable", "postgres://[::1]:5433/fdai"] {
        assert!(off(token, copy) && off("FDAI_SLACK_BOT_TOKEN", copy) && off("FDAI_MAIL_LOGIC_APP_URL", copy), "{copy}");
        assert!(!off("FDAI_DATABASE_URL", copy));
        assert!(!super::channel_is_off(token, Some(copy), true, false) && !super::channel_is_off(token, Some(copy), false, true));
    }
    for own in ["postgresql://u:p@127.0.0.1:5432/fdai?options=-c%20role%3Dx", "postgresql://u@localhost/fdai", "postgresql://u@db.example.com:6432/other"] {
        assert!(!off(token, own), "{own}");
    }
    assert!(!super::channel_is_off(token, None, false, false));
}
