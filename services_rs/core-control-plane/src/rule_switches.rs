// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which subscription security guard rules people turned off.
//!
//! The Console stores a switch in `state_kv`. The guard judges snapshots as they arrive and cannot
//! read the database for each one, so Core keeps the current set here.
#![deny(clippy::all)]

use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::rule_switch::RULE_ACTIVATION_KEY_PREFIX;
use std::collections::BTreeSet;
use std::sync::RwLock;

const GUARD_RULE_PREFIX: &str = "sub-shield.";

static SWITCHED_OFF: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

/// The signatures, such as `AP-13`, of the guard rules that are off now.
pub(crate) fn switched_off() -> BTreeSet<String> {
    SWITCHED_OFF.read().map(|off| off.clone()).unwrap_or_default()
}

/// Reads the switches again. After a failed read the last known switches stay in place.
pub(crate) async fn refresh(dsn: &str) -> Result<(), String> {
    let config = PgConnectionConfig::from_dsn(dsn).map_err(|_| String::from("database address"))?;
    let mut client = PgWireClient::checkout_pooled(&config).await?;
    let prefix = format!("{RULE_ACTIVATION_KEY_PREFIX}{GUARD_RULE_PREFIX}");
    let sql = format!(
        "SELECT upper(substr(key, length('{prefix}') + 1)) FROM state_kv \
         WHERE starts_with(key, '{prefix}') AND value->>'enabled' = 'false'"
    );
    let rows = client.simple_query(&sql).await?.rows;
    PgWireClient::checkin_pooled(&config, client).await;
    let off = rows.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect();
    if let Ok(mut current) = SWITCHED_OFF.write() {
        *current = off;
    }
    Ok(())
}

/// Whether the rule that raised an alert is off. An alert names its rule in the first brackets of its
/// title that hold one, such as `[FDAI HIGH][AP-05]`.
pub(crate) fn raised_by_switched_off_rule(title: &str, off: &BTreeSet<String>) -> bool {
    if off.is_empty() {
        return false;
    }
    let named = title.split('[').skip(1).filter_map(|part| part.split(']').next()).find_map(rule_of);
    named.is_some_and(|rule| off.contains(rule))
}

fn rule_of(tag: &str) -> Option<&str> {
    if tag == "MULTILAYER-CHAIN" {
        return Some("INV-06");
    }
    // The silent sensor alert is tagged `INV-04/10`, and INV-04 is the rule that judges it.
    let tag = tag.split('/').next().unwrap_or(tag);
    let (family, number) = tag.split_once('-')?;
    let known = matches!(family, "AP" | "INV" | "ENTRA" | "SC" | "MCP");
    (known && number.len() == 2 && number.bytes().all(|b| b.is_ascii_digit())).then_some(tag)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_database::with_test_database;

    #[test]
    fn an_alert_is_held_back_only_when_its_own_rule_is_off() {
        let off = BTreeSet::from([String::from("AP-05"), String::from("INV-04"), String::from("INV-06")]);
        for title in [
            "[FDAI HIGH][AP-05] Subscription Attack Path Detected",
            "[FDAI CRITICAL][INV-04/10][SILENT-LOSS] Security Sensor Heartbeat Lost",
            "[FDAI CRITICAL][MULTILAYER-CHAIN] Cross-Layer Weak-Signal Escalation",
        ] {
            assert!(raised_by_switched_off_rule(title, &off), "{title}");
        }
        for title in [
            "[FDAI HIGH][AP-06] Subscription Attack Path Detected, like AP-05",
            "[FDAI HIGH] Budget exceeded",
            "Storage key listed",
        ] {
            assert!(!raised_by_switched_off_rule(title, &off), "{title}");
        }
        assert!(!raised_by_switched_off_rule("[FDAI HIGH][AP-05]", &BTreeSet::new()));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_guard_rule_is_off_until_someone_turns_it_on_again() {
        with_test_database(|db| async move {
            let save = |rule: &'static str, enabled: bool| {
                let sql = format!(
                    "INSERT INTO state_kv (key, value) VALUES \
                     ('{RULE_ACTIVATION_KEY_PREFIX}{rule}', '{{\"enabled\": {enabled}}}') \
                     ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value"
                );
                let db = &db;
                async move { db.query(&sql).await }
            };
            save("sub-shield.sc-05", false).await;
            save("sub-shield.sc-03", true).await;
            save("another.rule", false).await;
            refresh(&db.dsn).await.expect("read");
            assert_eq!(switched_off(), BTreeSet::from([String::from("SC-05")]));
            save("sub-shield.sc-05", true).await;
            refresh(&db.dsn).await.expect("read");
            assert!(switched_off().is_empty());
        })
        .await;
    }
}
