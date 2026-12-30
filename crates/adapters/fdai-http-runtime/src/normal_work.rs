// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Work that people registered as normal, so mandatory monitoring does not alert on it.
//!
//! The Console saves the entries and Core reads them. An entry is one account and one kind of work,
//! so an account that may deploy still raises an alert when it assigns a role.
#![deny(clippy::all)]

use crate::pg_adapter::pg_quote_literal;
use crate::rule_switch::SwitchedBy;
use serde_json::json;

/// One row per account and kind of work.
pub const NORMAL_WORK_KEY_PREFIX: &str = "operator-state:governance:normal-work:";
/// One row per change. Core copies each row to the audit log and adds only the number of that entry.
pub const NORMAL_WORK_CHANGE_KEY_PREFIX: &str = "operator-state:governance:normal-work-change:";
/// Exists after a person has gone through the list, also when nothing was registered.
pub const NORMAL_WORK_REVIEW_KEY: &str = "operator-state:governance:normal-work-review";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkKind {
    /// Deployments and setting changes, with the publish profiles and keys that they need.
    Deploy,
    KeyRead,
    /// Role assignments in working hours.
    RoleAssignment,
    DiskExport,
    HighCostCompute,
}

impl WorkKind {
    pub const ALL: [Self; 5] =
        [Self::Deploy, Self::KeyRead, Self::RoleAssignment, Self::DiskExport, Self::HighCostCompute];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Deploy => "deploy",
            Self::KeyRead => "key_read",
            Self::RoleAssignment => "role_assignment",
            Self::DiskExport => "disk_export",
            Self::HighCostCompute => "high_cost_compute",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == raw)
    }

    /// The controls that stay quiet for a registered account. `ex-03` and `al-29` accept both a
    /// deployment identity and a key reader, and the narrower of the two is suggested.
    #[must_use]
    pub const fn controls(self) -> &'static [&'static str] {
        match self {
            Self::Deploy => &[
                "fdai.mon.al-01",
                "fdai.mon.al-09",
                "fdai.mon.al-10",
                "fdai.mon.al-14",
                "fdai.mon.al-23",
                "fdai.mon.al-25",
                "fdai.mon.al-26",
                "fdai.mon.al-28",
                "fdai.mon.pq-03",
            ],
            Self::KeyRead => &[
                "fdai.mon.al-02",
                "fdai.mon.al-03",
                "fdai.mon.al-04",
                "fdai.mon.al-19",
                "fdai.mon.al-21",
                "fdai.mon.al-29",
                "fdai.mon.ex-03",
            ],
            Self::RoleAssignment => &["fdai.mon.al-06"],
            Self::DiskExport => &["fdai.mon.al-22"],
            Self::HighCostCompute => &["fdai.mon.al-31"],
        }
    }
}

/// One account and what it normally does. Accounts are compared without regard to case.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NormalWork {
    pub kind: WorkKind,
    pub principal: String,
}

impl NormalWork {
    #[must_use]
    pub fn new(kind: WorkKind, principal: &str) -> Self {
        Self { kind, principal: principal.trim().to_ascii_lowercase() }
    }

    fn name(&self) -> String {
        format!("{}:{}", self.kind.as_str(), self.principal)
    }
}

/// The statement that registers or removes `items` and records each real change.
///
/// The answer has one row with the number of entries that changed. `items` may be empty when a
/// person found nothing to register: then only the review is recorded.
#[must_use]
pub fn save_normal_work_sql(items: &[NormalWork], registered: bool, by: SwitchedBy<'_>) -> String {
    let actor_name = by.name.map(str::trim).filter(|name| !name.is_empty());
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=this JSON text goes through pg_quote_literal below
    let actor = json!({ "schema_version": "1.0.0", "actor_id": by.id, "actor_name": actor_name });
    let actor = pg_quote_literal(&actor.to_string());
    let prefix = pg_quote_literal(NORMAL_WORK_KEY_PREFIX);
    let change_prefix = pg_quote_literal(NORMAL_WORK_CHANGE_KEY_PREFIX);
    let review_key = pg_quote_literal(NORMAL_WORK_REVIEW_KEY);
    let asked: Vec<String> = items
        .iter()
        .map(|item| {
            format!(
                "({}, {}, {})",
                pg_quote_literal(&item.name()),
                pg_quote_literal(item.kind.as_str()),
                pg_quote_literal(&item.principal)
            )
        })
        .collect();
    let asked = if asked.is_empty() {
        String::from("SELECT ''::text, ''::text, ''::text WHERE false")
    } else {
        format!("VALUES {}", asked.join(", "))
    };
    let now_ms = "jsonb_build_object('at_ms', (extract(epoch FROM clock_timestamp()) * 1000)::bigint)";
    let entry = format!("{actor}::jsonb || {now_ms} || jsonb_build_object('kind', kind, 'principal', principal)");
    let changed = if registered {
        format!(
            "INSERT INTO state_kv (key, value, updated_at) SELECT {prefix} || name, {entry}, NOW() FROM asked \
             ON CONFLICT (key) DO NOTHING RETURNING key"
        )
    } else {
        format!("DELETE FROM state_kv WHERE key IN (SELECT {prefix} || name FROM asked) RETURNING key")
    };
    // The lock makes two people who save at the same moment wait for each other.
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=every text went through pg_quote_literal above, and the other value is a boolean
    format!(
        "SELECT pg_advisory_xact_lock(hashtextextended({prefix}, 0)); \
         WITH asked(name, kind, principal) AS ({asked}), \
         changed AS ({changed}), \
         recorded AS ( \
             INSERT INTO state_kv (key, value, updated_at) \
             SELECT {change_prefix} || lpad((extract(epoch FROM clock_timestamp()) * 1000000)::bigint::text, 17, '0') \
                    || ':' || name, {entry} || jsonb_build_object('registered', {registered}), NOW() \
             FROM asked JOIN changed ON changed.key = {prefix} || name \
             RETURNING key \
         ), reviewed AS ( \
             INSERT INTO state_kv (key, value, updated_at) VALUES ({review_key}, {actor}::jsonb || {now_ms}, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW() \
             RETURNING key \
         ) SELECT (SELECT count(*) FROM recorded)::text FROM reviewed"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_quoted_and_an_empty_list_records_only_the_review() {
        let by = SwitchedBy { id: "oid-1", name: Some("o'neil@example.com") };
        let item = NormalWork::new(WorkKind::Deploy, " It's@Example.com ");
        let sql = save_normal_work_sql(&[item], true, by);
        assert!(sql.contains("'deploy:it''s@example.com'"), "{sql}");
        assert!(sql.contains("o''neil@example.com"), "{sql}");
        let sql = save_normal_work_sql(&[], true, by);
        assert!(sql.contains("WHERE false") && sql.contains(NORMAL_WORK_REVIEW_KEY), "{sql}");
    }

    #[test]
    fn a_control_belongs_to_one_kind_and_a_kind_reads_back_from_its_name() {
        let mut seen = std::collections::BTreeSet::new();
        for kind in WorkKind::ALL {
            assert_eq!(WorkKind::parse(kind.as_str()), Some(kind));
            assert!(kind.controls().iter().all(|control| seen.insert(*control)));
        }
        assert_eq!(WorkKind::parse("anything"), None);
    }
}
