//! Which subscriptions Core observes, refreshed while it runs.
//!
//! The installer grants Core read-only access at a management group, so new subscriptions become
//! readable without a redeploy. This module notices them: when the saved scope is marked
//! `autoInclude`, every enabled subscription Core can read is added to it. A scope an operator
//! saved without that mark is a deliberate choice and is never widened.
//!
//! Collectors get the result from [`crate::azure_inventory_observer::parse_saved_azure_scope_specs`]
//! (which adds [`automatic`] to an `autoInclude` scope) or from [`monitored`]. Nothing here grants
//! access or changes an Azure resource (`execution_authority = false`).
#![deny(clippy::all)]

use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use std::sync::RwLock;
use std::time::Duration;

pub(crate) const AZURE_SCOPE_KV_KEY: &str = "settings:onboarding:azure-scope:v1";
/// Where Core publishes the automatic list, in the shape of the saved scope, for the console to show.
const AUTOMATIC_KV_KEY: &str = "runtime:azure-scope:automatic:v1";
/// Upper bound of subscriptions observed at once (same bound as the environment list).
pub(crate) const MAX_OBSERVED: usize = 256;
/// Same bound as the scope that Settings accepts.
const MAX_RESOURCE_GROUPS: usize = 200;
const REFRESH_INTERVAL: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Observed {
    /// Saved whole-subscription entries. Entries limited to resource groups are left out, because
    /// readers of this list query whole subscriptions.
    saved: Vec<String>,
    /// Readable subscriptions that the saved scope does not name. Empty unless `autoInclude`.
    automatic: Vec<String>,
}

static OBSERVED: RwLock<Observed> = RwLock::new(Observed {
    saved: Vec::new(),
    automatic: Vec::new(),
});

fn snapshot() -> Observed {
    OBSERVED.read().map(|g| g.clone()).unwrap_or_default()
}

/// Subscriptions found by discovery that the saved scope does not name.
#[must_use]
pub(crate) fn automatic() -> Vec<String> {
    snapshot().automatic
}

fn merge(lists: [&[String]; 3]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in lists.into_iter().flatten() {
        if out.len() < MAX_OBSERVED && !out.iter().any(|s| s.eq_ignore_ascii_case(id)) {
            out.push(id.clone());
        }
    }
    out
}

/// `configured` (the environment list) plus the saved and the automatically included subscriptions.
#[must_use]
pub(crate) fn monitored(configured: &[String]) -> Vec<String> {
    let now = snapshot();
    merge([configured, &now.saved, &now.automatic])
}

/// The installer sets `FDAI_OBSERVE_SCOPE=management-group`. Only then does a scope that no operator
/// chose start with `autoInclude`; an operator can turn it on or off in Settings on any installation.
#[must_use]
pub(crate) fn follows_management_group(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| v.trim().eq_ignore_ascii_case("management-group"))
}

#[must_use]
pub(crate) fn follows_management_group_from_env() -> bool {
    follows_management_group(std::env::var("FDAI_OBSERVE_SCOPE").ok().as_deref())
}

/// The resource groups an installation is limited to, or `None` when it is not limited to groups.
/// The installer grants Core read access on `FDAI_OBSERVE_RGS`, or on its own group when the list is
/// empty. An empty result means that no usable name is known, which is never the whole subscription.
#[must_use]
fn installed_resource_groups(scope: Option<&str>, groups: Option<&str>, own: Option<&str>) -> Option<Vec<String>> {
    if !scope.is_some_and(|v| v.trim().eq_ignore_ascii_case("rg")) {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for raw in [groups, own].into_iter().flatten() {
        for name in raw.split(',').map(str::trim) {
            if out.len() < MAX_RESOURCE_GROUPS
                && crate::azure_inventory_observer::is_valid_rg_name(name)
                && !out.iter().any(|g| g.eq_ignore_ascii_case(name))
            {
                out.push(name.to_string());
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    Some(out)
}

fn installed_resource_groups_from_env() -> Option<Vec<String>> {
    let var = |key: &str| std::env::var(key).ok();
    installed_resource_groups(
        var("FDAI_OBSERVE_SCOPE").as_deref(),
        var("FDAI_OBSERVE_RGS").as_deref(),
        var("AZURE_RESOURCE_GROUP").as_deref(),
    )
}

/// The scope Core saves at first start: what the installation was told to observe.
fn initial_scope(subscriptions: &[String], groups: Option<&[String]>, auto_include: bool) -> Result<Value, String> {
    if groups.is_some_and(<[String]>::is_empty) {
        return Err(String::from("the installation observes resource groups, but none is named"));
    }
    let mode = if groups.is_some() { "resourceGroups" } else { "all" };
    let scopes: Vec<Value> = subscriptions
        .iter()
        .map(|id| json!({ "subscriptionId": id, "mode": mode, "resourceGroups": groups.unwrap_or_default() }))
        .collect();
    let mut record = json!({ "version": 1, "scopes": scopes });
    if auto_include && groups.is_none() {
        record["autoInclude"] = Value::Bool(true);
    }
    Ok(record)
}

pub(crate) fn initial_scope_from_env(subscriptions: &[String]) -> Result<Value, String> {
    initial_scope(
        subscriptions,
        installed_resource_groups_from_env().as_deref(),
        follows_management_group_from_env(),
    )
}

/// True when a saved record asks for new subscriptions to be included.
#[must_use]
pub(crate) fn is_auto_include(record: &Value) -> bool {
    record.get("autoInclude").and_then(Value::as_bool) == Some(true)
        && record.get("disconnected").and_then(Value::as_bool) != Some(true)
}

fn listed_ids(record: &Value) -> Vec<(String, bool)> {
    let is_rg = |s: &Value| {
        s.get("mode")
            .and_then(Value::as_str)
            .is_some_and(|m| m.eq_ignore_ascii_case("resourceGroups") || m.eq_ignore_ascii_case("resource_groups"))
    };
    let scopes = record.get("scopes").and_then(Value::as_array);
    scopes
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s.get("subscriptionId")?.as_str()?.trim().to_ascii_lowercase(), is_rg(s))))
        .collect()
}

/// `discovered`: `None` when discovery was not run or failed, which keeps the last known list. A
/// failed read must not shrink monitoring.
fn next_state(record: Option<&Value>, discovered: Option<Vec<String>>, previous: &Observed) -> Observed {
    let Some(record) = record else {
        return Observed::default();
    };
    if record.get("disconnected").and_then(Value::as_bool) == Some(true) {
        return Observed::default();
    }
    let listed = listed_ids(record);
    let saved = listed.iter().filter(|(_, rg)| !rg).map(|(id, _)| id.clone()).collect();
    let automatic = if is_auto_include(record) {
        discovered
            .unwrap_or_else(|| previous.automatic.clone())
            .into_iter()
            .map(|id| id.to_ascii_lowercase())
            .filter(|id| !listed.iter().any(|(l, _)| l == id))
            .take(MAX_OBSERVED)
            .collect()
    } else {
        Vec::new()
    };
    Observed { saved, automatic }
}

/// Matches a scope that Core itself wrote at first start: no operator ever saved or disconnected it.
fn untouched_scope_condition() -> String {
    format!(
        "key = {} AND NOT (value ? 'autoInclude') AND NOT (value ? 'disconnected') \
           AND NOT EXISTS (SELECT 1 FROM state_kv AS audit \
                           WHERE audit.key LIKE 'console-audit:settings.onboarding.azure\\_scope\\_%')",
        pg_quote_literal(AZURE_SCOPE_KV_KEY)
    )
}

/// Corrects, once, a scope that an earlier version wrote at first start. An installation that
/// follows a management group from before `autoInclude` gets that mark. An installation limited to
/// resource groups was saved as the whole subscription, and gets its resource groups.
fn upgrade_untouched_scope_sql(groups: Option<&[String]>) -> Option<String> {
    let untouched = untouched_scope_condition();
    let Some(groups) = groups else {
        return Some(format!(
            "UPDATE state_kv SET value = jsonb_set(value, '{{autoInclude}}', 'true'::jsonb), updated_at = NOW() \
             WHERE {untouched}"
        ));
    };
    if groups.is_empty() {
        return None;
    }
    let limit = json!({ "mode": "resourceGroups", "resourceGroups": groups }).to_string();
    Some(format!(
        "UPDATE state_kv SET value = jsonb_set(value, '{{scopes}}', \
           (SELECT jsonb_agg(entry || {}::jsonb) FROM jsonb_array_elements(value->'scopes') AS entry)), \
           updated_at = NOW() \
         WHERE {untouched} AND value @> '{{\"scopes\":[{{\"mode\":\"all\"}}]}}'::jsonb",
        pg_quote_literal(&limit)
    ))
}

async fn load_record(pg: &PgConnectionConfig) -> Result<Option<Value>, String> {
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(AZURE_SCOPE_KV_KEY)
    );
    let q = PgWireClient::query_once(pg, &sql).await?;
    let raw = q.rows.first().and_then(|r| r.first()).and_then(|v| v.as_deref());
    Ok(raw.and_then(|r| fdai_http_runtime::serde_json::from_str(r).ok()))
}

fn publish_automatic_sql(automatic: &[String]) -> String {
    let scopes: Vec<Value> = automatic
        .iter()
        .map(|id| json!({ "subscriptionId": id, "mode": "all", "resourceGroups": [] }))
        .collect();
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        pg_quote_literal(AUTOMATIC_KV_KEY),
        pg_quote_literal(&json!({ "version": 1, "scopes": scopes }).to_string())
    )
}

/// `published` is the list the console currently sees; it is written only when it changes.
async fn refresh_once(pg: &PgConnectionConfig, published: &mut Option<Vec<String>>) {
    // An unreadable database is not an empty scope: keep the last known state.
    let Ok(record) = load_record(pg).await else {
        return;
    };
    let auto = record.as_ref().is_some_and(is_auto_include);
    let discovered = if auto {
        match crate::azure_inventory_observer::discover_readable_subscriptions().await {
            Ok(ids) => Some(ids),
            Err(err) => {
                eprintln!("OBSERVED_SUBSCRIPTIONS_DISCOVERY_WARN: {err}");
                None
            }
        }
    } else {
        None
    };
    let known = discovered.is_some() || !auto;
    let next = next_state(record.as_ref(), discovered, &snapshot());
    if known
        && published.as_ref() != Some(&next.automatic)
        && PgWireClient::query_once(pg, &publish_automatic_sql(&next.automatic)).await.is_ok()
    {
        *published = Some(next.automatic.clone());
    }
    if let Ok(mut guard) = OBSERVED.write() {
        if guard.automatic != next.automatic {
            println!(
                "OBSERVED_SUBSCRIPTIONS: {} saved, {} included automatically",
                next.saved.len(),
                next.automatic.len()
            );
        }
        *guard = next;
    }
}

/// Keeps the observed subscriptions current. Does nothing without a database.
pub fn spawn_refresh_from_env() {
    let Some(pg) = std::env::var("FDAI_DATABASE_URL")
        .ok()
        .and_then(|dsn| PgConnectionConfig::from_dsn(&dsn).ok())
    else {
        return;
    };
    tokio::spawn(async move {
        let mut published = None;
        let groups = installed_resource_groups_from_env();
        let mut upgrade = (groups.is_some() || follows_management_group_from_env())
            .then(|| upgrade_untouched_scope_sql(groups.as_deref()))
            .flatten();
        loop {
            if let Some(sql) = &upgrade {
                if PgWireClient::query_once(&pg, sql).await.is_ok() {
                    upgrade = None;
                }
            }
            refresh_once(&pg, &mut published).await;
            tokio::time::sleep(REFRESH_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "00000000-0000-0000-0000-00000000000a";
    const B: &str = "00000000-0000-0000-0000-00000000000b";
    const C: &str = "00000000-0000-0000-0000-00000000000c";

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn auto_include_adds_only_subscriptions_the_scope_does_not_name() {
        let record = json!({"autoInclude": true, "scopes": [
            {"subscriptionId": A, "mode": "all"},
            {"subscriptionId": B, "mode": "resourceGroups", "resourceGroups": ["rg-a"]}
        ]});
        let next = next_state(Some(&record), Some(ids(&[A, &B.to_uppercase(), C])), &Observed::default());
        assert_eq!(next.saved, ids(&[A]), "a resource-group scope is not a whole subscription");
        assert_eq!(next.automatic, ids(&[C]), "B keeps its resource-group limit");
    }

    #[test]
    fn an_operator_choice_or_a_disconnect_is_never_widened() {
        let chosen = json!({"scopes": [{"subscriptionId": A, "mode": "all"}]});
        let found = Some(ids(&[A, B, C]));
        assert!(next_state(Some(&chosen), found.clone(), &Observed::default()).automatic.is_empty());
        let off = json!({"autoInclude": true, "disconnected": true, "scopes": []});
        assert_eq!(next_state(Some(&off), found.clone(), &Observed::default()), Observed::default());
        assert_eq!(next_state(None, found, &Observed::default()), Observed::default());
    }

    #[test]
    fn a_failed_discovery_keeps_the_last_known_subscriptions() {
        let record = json!({"autoInclude": true, "scopes": [{"subscriptionId": A, "mode": "all"}]});
        let previous = Observed { saved: ids(&[A]), automatic: ids(&[B]) };
        assert_eq!(next_state(Some(&record), None, &previous).automatic, ids(&[B]));
        assert!(next_state(Some(&record), Some(Vec::new()), &previous).automatic.is_empty());
    }

    #[test]
    fn merge_is_case_insensitive_and_bounded() {
        assert_eq!(merge([&ids(&[A]), &ids(&[&A.to_uppercase(), B]), &ids(&[B, C])]), ids(&[A, B, C]));
        let many: Vec<String> = (0..MAX_OBSERVED + 9).map(|i| format!("sub-{i}")).collect();
        assert_eq!(merge([&many, &[], &[]]).len(), MAX_OBSERVED);
    }

    #[test]
    fn only_the_management_group_setting_marks_a_default_scope() {
        assert!(follows_management_group(Some(" Management-Group ")));
        for off in [None, Some(""), Some("subscription"), Some("rg")] {
            assert!(!follows_management_group(off), "{off:?}");
        }
    }

    #[test]
    fn the_published_list_has_the_shape_of_a_saved_scope() {
        let sql = publish_automatic_sql(&ids(&[A]));
        assert!(sql.contains(AUTOMATIC_KV_KEY) && sql.contains(&format!(r#""subscriptionId":"{A}""#)));
        assert!(publish_automatic_sql(&[]).contains(r#""scopes":[]"#), "an empty list clears the old one");
    }

    #[test]
    fn upgrade_touches_only_a_scope_no_operator_ever_saved() {
        let groups = ids(&["rg-a", "rg-b"]);
        for sql in [upgrade_untouched_scope_sql(None), upgrade_untouched_scope_sql(Some(&groups))] {
            let sql = sql.expect("an upgrade");
            assert!(sql.contains("NOT (value ? 'autoInclude') AND NOT (value ? 'disconnected')"));
            assert!(sql.contains(r"NOT EXISTS") && sql.contains(r"console-audit:settings.onboarding.azure\_scope\_%"));
        }
        let sql = upgrade_untouched_scope_sql(Some(&groups)).expect("an upgrade");
        assert!(sql.contains(r#""resourceGroups":["rg-a","rg-b"]"#) && !sql.contains("'{autoInclude}'"));
        assert!(sql.contains(r#"value @> '{"scopes":[{"mode":"all"}]}'::jsonb"#));
        assert_eq!(upgrade_untouched_scope_sql(Some(&[])), None, "no known group changes nothing");
    }

    #[test]
    fn an_installation_limited_to_resource_groups_never_starts_with_the_subscription() {
        let subs = ids(&[A]);
        let named = installed_resource_groups(Some(" RG "), Some("rg-app, rg-data,RG-APP,bad name"), Some("rg-own"));
        assert_eq!(named, Some(ids(&["rg-app", "rg-data"])));
        for unnamed in [None, Some(""), Some(" , ")] {
            assert_eq!(installed_resource_groups(Some("rg"), unnamed, Some("rg-own")), Some(ids(&["rg-own"])));
        }
        let record = initial_scope(&subs, named.as_deref(), true).expect("a scope");
        assert_eq!(record, json!({"version": 1, "scopes": [
            {"subscriptionId": A, "mode": "resourceGroups", "resourceGroups": ["rg-app", "rg-data"]}
        ]}));
        assert!(next_state(Some(&record), Some(ids(&[A, B])), &Observed::default()) == Observed::default());
        assert!(initial_scope(&subs, installed_resource_groups(Some("rg"), None, None).as_deref(), false).is_err());
    }

    #[test]
    fn other_installations_start_with_whole_subscriptions() {
        let subs = ids(&[A, B]);
        for (scope, auto) in [(None, false), (Some("subscription"), false), (Some("management-group"), true)] {
            let groups = installed_resource_groups(scope, Some("rg-app"), Some("rg-own"));
            assert_eq!(groups, None, "{scope:?}");
            let record = initial_scope(&subs, None, follows_management_group(scope)).expect("a scope");
            assert_eq!(is_auto_include(&record), auto, "{scope:?}");
            assert_eq!(next_state(Some(&record), None, &Observed::default()).saved, subs);
        }
    }
}
