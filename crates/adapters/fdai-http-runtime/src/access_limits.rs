// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The roles that Owners save in the Console, applied to every signed-in person.
//!
//! A saved role only limits. A person has the lower of the role in the sign-in and the saved role, and
//! no role at all after an Owner removed the access. A saved role never raises anybody: only Entra can
//! give more, so a write to this store is not a way to more permissions.
//!
//! Only records that carry `"effective": true` count. Records of an older version said on the screen
//! that they change nothing, and they still change nothing after an update.

use crate::auth::OperatorRole;
use crate::runtime_settings_store::database_from_env;
use fdai_adapter_postgres::{PgConnectionConfig, PgWireClient};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::sync::{PoisonError, RwLock};
use std::time::Duration;

/// How long a change by another replica can take to apply here.
const REFRESH_INTERVAL: Duration = Duration::from_secs(15);
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
/// The table does not exist before the first migration, so nobody has saved a role yet.
const NO_TABLE: &str = "42P01";

const SAVED_ROLES: &str = "SELECT value::text, (extract(epoch FROM updated_at) * 1000000)::bigint::text \
     FROM state_kv WHERE starts_with(key, 'settings:iam:user:') AND value->>'effective' = 'true'";

/// What a record allows at most. `None` is no access.
type Limit = Option<OperatorRole>;

#[derive(Debug, Default)]
struct Limits {
    /// By the ID or email that the Owner chose. A sign-in is only matched here.
    chosen: HashMap<String, (i64, Limit)>,
    /// Also by the other names that were known when the record was saved. A chat channel knows a person by
    /// one name only, so there the other names count too.
    known_as: HashMap<String, (i64, Limit)>,
}

#[derive(Debug)]
enum State {
    /// This process does not use saved roles, such as a Hub.
    Off,
    /// The records were not read yet, so a removed person cannot be told from others.
    Unread,
    Read(Limits),
}

static STATE: RwLock<State> = RwLock::new(State::Off);

/// Reads the saved roles and keeps them fresh. Call it before the service answers requests.
pub async fn load_and_watch_from_env() {
    if let Some(config) = database_from_env() {
        load_and_watch(config).await;
    }
}

pub async fn load_and_watch(config: PgConnectionConfig) {
    // fdai-ignore: fdai-ql/hot-causal-zero-shot-sqli reason=the only statement is a constant without any value from outside
    let first = match read(&config).await {
        Ok(limits) => State::Read(limits),
        Err(code) => {
            eprintln!("the saved roles are not read yet ({code}); until then everybody can only read");
            State::Unread
        }
    };
    *STATE.write().unwrap_or_else(PoisonError::into_inner) = first;
    tokio::spawn(async move {
        let mut failing = false;
        loop {
            tokio::time::sleep(REFRESH_INTERVAL).await;
            // The last known roles stay in force when the database does not answer.
            let result = refresh(&config).await;
            if let (Err(code), false) = (&result, failing) {
                eprintln!("the saved roles were not read again ({code}); the last known ones stay in force");
            }
            failing = result.is_err();
        }
    });
}

/// Reads the saved roles now, so that a change that was just saved applies in this process at once.
///
/// # Errors
/// Returns a stable code when the database does not answer. The known roles stay in force.
pub async fn refresh(config: &PgConnectionConfig) -> Result<(), &'static str> {
    // fdai-ignore: fdai-ql/hot-causal-zero-shot-sqli reason=the only statement is a constant without any value from outside
    let limits = read(config).await?;
    let mut state = STATE.write().unwrap_or_else(PoisonError::into_inner);
    // A process that never watches the records, such as a test, keeps its roles as they are.
    if !matches!(*state, State::Off) {
        *state = State::Read(limits);
    }
    Ok(())
}

async fn read(config: &PgConnectionConfig) -> Result<Limits, &'static str> {
    // fdai-ignore: fdai-ql/hot-causal-zero-shot-sqli reason=the only statement is a constant without any value from outside
    let read = tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(config, SAVED_ROLES))
        .await
        .map_err(|_| "database_timeout")?;
    let rows = match read {
        Ok(found) => found.rows,
        Err(error) if error.contains(NO_TABLE) => Vec::new(),
        Err(_) => return Err("database_unavailable"),
    };
    Ok(Limits::from_rows(rows.iter().filter_map(|row| match row.as_slice() {
        [Some(value), Some(at)] => Some((value.as_str(), at.as_str())),
        _ => None,
    })))
}

/// The roles that a signed-in person really has. `names` are the object ID and the sign-in names.
pub(crate) fn effective(roles: BTreeSet<OperatorRole>, names: &[&str]) -> BTreeSet<OperatorRole> {
    match &*STATE.read().unwrap_or_else(PoisonError::into_inner) {
        State::Off => roles,
        State::Unread => at_most(roles, Some(OperatorRole::Reader)),
        State::Read(limits) => match newest(&limits.chosen, names) {
            Some(limit) => at_most(roles, limit),
            None => roles,
        },
    }
}

/// Whether the saved roles let a person of a chat channel do what needs `needed`. There is no sign-in in a
/// chat, so this only takes away: somebody without a saved role may do what the channel allows.
#[must_use]
pub fn chat_allows(names: &[&str], needed: OperatorRole) -> bool {
    let limit = match &*STATE.read().unwrap_or_else(PoisonError::into_inner) {
        State::Off => None,
        State::Unread => Some(Some(OperatorRole::Reader)),
        State::Read(limits) => newest(&limits.known_as, names),
    };
    within(limit, needed)
}

fn within(limit: Option<Limit>, needed: OperatorRole) -> bool {
    limit.is_none_or(|limit| limit.is_some_and(|role| needed.rank() <= role.rank()))
}

impl Limits {
    fn from_rows<'a>(rows: impl Iterator<Item = (&'a str, &'a str)>) -> Self {
        let mut limits = Self::default();
        for (value, at) in rows {
            let Ok(record) = serde_json::from_str::<Value>(value) else { continue };
            let field = |name: &str| record.get(name).and_then(Value::as_str).unwrap_or("").trim();
            let subject = field("subject_id").to_lowercase();
            if subject.is_empty() || record.get("effective") != Some(&Value::Bool(true)) {
                continue;
            }
            let limit = if record.get("revoked") == Some(&Value::Bool(true)) {
                None
            } else {
                // A role that this version does not know allows the least.
                Some(OperatorRole::parse_str(field("role")).filter(|r| r.rank() >= 0).unwrap_or(OperatorRole::Reader))
            };
            let decision = (at.parse().unwrap_or(0), limit);
            let others = record.get("names").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
            for name in others.map(|name| name.trim().to_lowercase()).chain([subject.clone()]).filter(|n| !n.is_empty()) {
                let kept = limits.known_as.entry(name).or_insert(decision);
                if order(&decision) > order(kept) {
                    *kept = decision;
                }
            }
            limits.chosen.insert(subject, decision);
        }
        limits
    }
}

/// The newest decision comes last, and of two at the same time the one that allows less.
fn order((at, limit): &(i64, Limit)) -> (i64, std::cmp::Reverse<i32>) {
    (*at, std::cmp::Reverse(limit.map_or(-1, OperatorRole::rank)))
}

/// One person can have a record by object ID and one by email. The newest decision counts.
fn newest(limits: &HashMap<String, (i64, Limit)>, names: &[&str]) -> Option<Limit> {
    names
        .iter()
        .filter_map(|name| limits.get(&name.trim().to_lowercase()))
        .max_by_key(|decision| order(decision))
        .map(|(_, limit)| *limit)
}

fn at_most(roles: BTreeSet<OperatorRole>, limit: Limit) -> BTreeSet<OperatorRole> {
    let Some(limit) = limit else { return BTreeSet::new() };
    if roles.iter().all(|role| role.rank() <= limit.rank()) {
        return roles;
    }
    // The sign-in carries more, so it also carries everything that the limit allows.
    BTreeSet::from([limit])
}

#[cfg(test)]
mod tests {
    use super::*;
    use OperatorRole::{Approver, BreakGlass, Contributor, Owner, Reader};

    const ALL: [OperatorRole; 5] = [Reader, Contributor, Approver, Owner, BreakGlass];

    impl Limits {
        fn of(&self, names: &[&str]) -> Option<Limit> {
            newest(&self.chosen, names)
        }
    }

    #[test]
    fn a_chat_knows_a_person_by_any_saved_name_and_a_sign_in_only_by_the_chosen_one() {
        let saved = limits(&[
            (r#"{"subject_id":"id-1","names":["Kim@example.com"],"revoked":true,"effective":true}"#, "5"),
            (r#"{"subject_id":"id-2","names":["lee@example.com"],"role":"Reader","effective":true}"#, "5"),
        ]);
        let may = |name: &str, needed| within(newest(&saved.known_as, &[name]), needed);
        for removed in ["ID-1", "kim@example.com"] {
            assert!(!may(removed, Reader) && !may(removed, Contributor), "{removed}");
        }
        assert!(may("lee@example.com", Reader) && !may("lee@example.com", Contributor));
        assert!(may("park@example.com", Contributor), "nobody saved a role for this person");
        // An email can go to another person later. That person signs in with another account.
        assert_eq!(saved.of(&["id-9", "kim@example.com"]), None);
        // The person got a role again, saved by email.
        let again = limits(&[
            (r#"{"subject_id":"id-1","names":["kim@example.com"],"revoked":true,"effective":true}"#, "5"),
            (r#"{"subject_id":"kim@example.com","names":["id-1"],"role":"Reader","effective":true}"#, "6"),
        ]);
        assert!(within(newest(&again.known_as, &["id-1"]), Reader));
        assert!(!within(Some(Some(Reader)), Contributor) && within(None, Owner), "before the first read only questions work");
    }

    fn limits(rows: &[(&str, &str)]) -> Limits {
        Limits::from_rows(rows.iter().copied())
    }

    #[test]
    fn a_saved_role_never_gives_more_than_the_sign_in() {
        // Every combination of sign-in roles against every limit.
        for bits in 0u32..32 {
            let roles: BTreeSet<_> = ALL.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, r)| *r).collect();
            let highest = roles.iter().map(|r| r.rank()).max();
            for limit in [None, Some(Reader), Some(Contributor), Some(Approver), Some(Owner)] {
                let after = at_most(roles.clone(), limit);
                let now = after.iter().map(|r| r.rank()).max();
                assert!(now <= highest, "{roles:?} with {limit:?} became {after:?}");
                assert!(now <= limit.map(OperatorRole::rank), "{roles:?} with {limit:?} became {after:?}");
                assert!(!after.contains(&BreakGlass) || roles.contains(&BreakGlass));
                assert!(!roles.is_empty() || after.is_empty(), "nobody gets a first role here");
            }
        }
    }

    #[test]
    fn a_lower_saved_role_limits_and_a_removed_one_ends_the_access() {
        let saved = limits(&[
            (r#"{"subject_id":"id-1","role":"Reader","effective":true}"#, "5"),
            (r#"{"subject_id":"Second@Example.com","role":"Owner","revoked":true,"effective":true}"#, "5"),
        ]);
        assert_eq!(saved.of(&["ID-1"]), Some(Some(Reader)));
        assert_eq!(saved.of(&["id-2", "second@example.com"]), Some(None));
        assert_eq!(saved.of(&["id-3", "third@example.com"]), None);
        assert_eq!(at_most(BTreeSet::from([Owner, Approver]), Some(Reader)), BTreeSet::from([Reader]));
        assert_eq!(at_most(BTreeSet::from([Contributor]), Some(Owner)), BTreeSet::from([Contributor]));
        assert!(at_most(BTreeSet::from([Owner]), None).is_empty());
    }

    #[test]
    fn records_of_an_older_version_change_nothing() {
        let saved = limits(&[
            (r#"{"subject_id":"id-1","role":"Reader"}"#, "5"),
            (r#"{"subject_id":"id-2","role":"Owner","revoked":true,"effective":false}"#, "5"),
            (r#"{"subject_id":"id-3","role":"Something new","effective":true}"#, "5"),
        ]);
        assert_eq!(saved.of(&["id-1"]), None);
        assert_eq!(saved.of(&["id-2"]), None);
        assert_eq!(saved.of(&["id-3"]), Some(Some(Reader)));
    }

    #[test]
    fn the_newest_decision_about_a_person_counts() {
        let removed = r#"{"subject_id":"a@example.com","role":"Approver","revoked":true,"effective":true}"#;
        let given = r#"{"subject_id":"id-1","role":"Approver","effective":true}"#;
        assert_eq!(limits(&[(removed, "5"), (given, "6")]).of(&["id-1", "a@example.com"]), Some(Some(Approver)));
        assert_eq!(limits(&[(removed, "6"), (given, "5")]).of(&["id-1", "a@example.com"]), Some(None));
        assert_eq!(limits(&[(removed, "5"), (given, "5")]).of(&["id-1", "a@example.com"]), Some(None));
    }
}
