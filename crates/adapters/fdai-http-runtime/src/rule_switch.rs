// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Saves an on or off switch of a rule together with who changed it.
//!
//! The Console and the operator service both save switches. They use one statement, so a switch can
//! never be stored without its change record.
#![deny(clippy::all)]

use crate::pg_adapter::pg_quote_literal;
use serde_json::{json, Value};

/// One row per rule: how the rule runs now.
pub const RULE_ACTIVATION_KEY_PREFIX: &str = "operator-state:governance:rule-activation:";
/// One row per change. Nothing updates or deletes these rows.
pub const RULE_CHANGE_KEY_PREFIX: &str = "operator-state:governance:rule-change:";

/// The person who pressed the switch.
#[derive(Clone, Copy, Debug)]
pub struct SwitchedBy<'a> {
    /// The account id of the sign-in token.
    pub id: &'a str,
    /// The sign-in name, when the token holds one.
    pub name: Option<&'a str>,
}

/// The statement that saves `activation` for `rule_id` and records the change.
///
/// `on_by_default` is how the rule runs while nobody has switched it. A repeat of the current state
/// is saved without a change record. The answer has one row, `true` when the switch changed.
pub fn save_rule_switch_sql(
    rule_id: &str,
    activation: &Value,
    on_by_default: bool,
    by: SwitchedBy<'_>,
) -> String {
    let after = activation.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=this JSON text goes through pg_quote_literal below
    let change = json!({
        "schema_version": "1.0.0",
        "rule_id": rule_id,
        "after": after,
        "actor_id": by.id,
        "actor_name": by.name.map(str::trim).filter(|name| !name.is_empty()),
    });
    let key = pg_quote_literal(&format!("{RULE_ACTIVATION_KEY_PREFIX}{rule_id}"));
    let value = pg_quote_literal(&activation.to_string());
    let change = pg_quote_literal(&change.to_string());
    let change_prefix = pg_quote_literal(RULE_CHANGE_KEY_PREFIX);
    let rule = pg_quote_literal(rule_id);
    // The lock makes two people who press at the same moment wait for each other, so each record
    // names the state that the person really changed. A row lock does not cover a missing row.
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=every text went through pg_quote_literal above, and the two other values are booleans
    format!(
        "SELECT pg_advisory_xact_lock(hashtextextended({key}, 0)); \
         WITH was AS ( \
             SELECT COALESCE((SELECT CASE WHEN lower(value->>'mode') = 'disabled' THEN false \
                                          ELSE (value->>'enabled')::boolean END \
                              FROM state_kv WHERE key = {key}), {on_by_default}) AS enabled \
         ), saved AS ( \
             INSERT INTO state_kv (key, value, updated_at) VALUES ({key}, {value}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW() \
             RETURNING key \
         ), recorded AS ( \
             INSERT INTO state_kv (key, value, updated_at) \
             SELECT {change_prefix} || lpad((extract(epoch FROM clock_timestamp()) * 1000000)::bigint::text, 17, '0') \
                    || ':' || {rule}, \
                    {change}::jsonb || jsonb_build_object('before', was.enabled, \
                      'at_ms', (extract(epoch FROM clock_timestamp()) * 1000)::bigint), \
                    NOW() \
             FROM was, saved WHERE was.enabled IS DISTINCT FROM {after} \
             RETURNING key \
         ) SELECT EXISTS (SELECT 1 FROM recorded)::text FROM saved"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_and_its_change_are_one_statement_with_quoted_values() {
        let by = SwitchedBy { id: "oid-1", name: Some("o'neil@example.com") };
        let sql = save_rule_switch_sql("rule.a", &json!({ "enabled": false }), true, by);
        assert!(sql.contains("'operator-state:governance:rule-activation:rule.a'"), "{sql}");
        assert!(sql.contains("'operator-state:governance:rule-change:'"), "{sql}");
        assert!(sql.contains("o''neil@example.com"), "{sql}");
        assert!(sql.contains("IS DISTINCT FROM false"), "{sql}");
    }
}
