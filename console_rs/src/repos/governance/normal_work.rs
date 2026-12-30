// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Normal work for mandatory monitoring: what people registered, and what they could register next.
//!
//! A suggestion is an account that raised alerts of one kind of work in the last 14 days. Only a
//! suggestion can be registered, so a typing error or an invented account never silences a control.

use super::*;
use crate::people_names::is_account;
use fdai_http_runtime::normal_work::{
    save_normal_work_sql, NormalWork, WorkKind, NORMAL_WORK_KEY_PREFIX, NORMAL_WORK_REVIEW_KEY,
};

const ENDPOINT: &str = "/api/v1/governance/normal-work";
const LOOK_BACK_DAYS: i64 = 14;
/// An account that started this recently can be an intruder, so a person has to look at it first.
const KNOWN_AFTER_MS: i64 = 3 * 86_400_000;
const KNOWN_AFTER_ALERTS: i64 = 3;
const MAX_SUGGESTIONS: usize = 200;

#[derive(Debug)]
struct Suggestion {
    work: NormalWork,
    alerts: i64,
    first_ms: i64,
    last_ms: i64,
    operation: String,
    resource: String,
    /// It also took a key or a credential, or changed who can sign in.
    sensitive: bool,
}

impl Suggestion {
    /// Whether the box is ticked at first. A person account, a new account, and work that
    /// hands out access or data are never ticked, because an attacker can look like all of them.
    fn likely_normal(&self, now_ms: i64) -> bool {
        !self.work.principal.contains('@')
            && !matches!(self.work.kind, WorkKind::RoleAssignment | WorkKind::DiskExport)
            && !(self.sensitive && self.work.kind != WorkKind::KeyRead)
            && self.alerts >= KNOWN_AFTER_ALERTS
            && now_ms - self.first_ms >= KNOWN_AFTER_MS
    }
}

fn suggestions_sql() -> String {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=only constant names of this program are inserted, and no request value reaches it
    let kinds: Vec<String> = WorkKind::ALL
        .into_iter()
        .flat_map(|kind| kind.controls().iter().map(move |control| format!("('{control}', '{}')", kind.as_str())))
        .collect();
    // fdai-ignore: fdai-ql/rust-sqli-format reason=only constant names of this program are inserted, and no request value reaches it
    format!(
        "WITH seen AS ( \
             SELECT k.kind, lower(btrim(substring(value->>'observation' FROM '\\[actor=([^;\\]]*)'))) AS principal, \
                    1 + COALESCE(substring(value->>'observation' FROM 'suppressed_duplicates=(\\d{{1,6}})')::bigint, 0) AS alerts, \
                    (extract(epoch FROM (COALESCE(value->>'first_detected_at', value->>'detected_at'))::timestamptz) * 1000)::bigint AS first_ms, \
                    (extract(epoch FROM (value->>'detected_at')::timestamptz) * 1000)::bigint AS last_ms, \
                    COALESCE(substring(value->>'observation' FROM '[\\[ ]op=([^;\\]]*)'), '') AS operation, \
                    COALESCE(value->>'resource', '') AS resource \
             FROM state_kv JOIN (VALUES {}) AS k(control, kind) ON k.control = value->>'category' \
             WHERE starts_with(key, 'runtime:operational-alert:') \
               AND value->>'surface' = 'mandatory_monitoring_observer' \
               AND value->>'detected_at' ~ '^\\d{{4}}-\\d\\d-\\d\\dT' \
               AND updated_at > NOW() - INTERVAL '{LOOK_BACK_DAYS} days' \
         ) SELECT kind, principal, sum(alerts)::text, min(first_ms)::text, max(last_ms)::text, \
                  (array_agg(operation ORDER BY last_ms DESC))[1], (array_agg(resource ORDER BY last_ms DESC))[1], \
                  bool_or(operation ~* '(/action$|/list|managedidentity/|authorization/)')::text \
           FROM seen WHERE principal <> '' GROUP BY kind, principal ORDER BY sum(alerts) DESC LIMIT {MAX_SUGGESTIONS}",
        kinds.join(", ")
    )
}

async fn suggestions(db: &DbHandle) -> Result<Vec<Suggestion>, String> {
    let rows = db.query_single_readonly(&suggestions_sql()).await?.rows;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let principal = cell_str(row, 1);
            // A record without a caller, and a check of FDAI itself, name no account.
            is_account(&principal).then_some(())?;
            Some(Suggestion {
                work: NormalWork::new(WorkKind::parse(&cell_str(row, 0))?, &principal),
                alerts: cell_i64(row, 2)?,
                first_ms: cell_i64(row, 3)?,
                last_ms: cell_i64(row, 4)?,
                operation: cell_str(row, 5),
                resource: cell_str(row, 6),
                sensitive: cell_str(row, 7) == "true",
            })
        })
        .collect())
}

/// The registered entries, newest first, and when a person last went through the list.
async fn registered(db: &DbHandle) -> Result<(Vec<(NormalWork, Value)>, Value), String> {
    let sql = format!(
        "SELECT key, value::text FROM state_kv \
         WHERE starts_with(key, '{NORMAL_WORK_KEY_PREFIX}') OR key = '{NORMAL_WORK_REVIEW_KEY}' \
         ORDER BY (value->>'at_ms')::bigint DESC NULLS LAST, key"
    );
    let (mut entries, mut review) = (Vec::new(), Value::Null);
    for row in &db.query_single_readonly(&sql).await?.rows {
        let Ok(value) = serde_json::from_str::<Value>(&cell_str(row, 1)) else { continue };
        if cell_str(row, 0) == NORMAL_WORK_REVIEW_KEY {
            review = value;
        } else if let (Some(kind), Some(principal)) =
            (value["kind"].as_str().and_then(WorkKind::parse), value["principal"].as_str())
        {
            entries.push((NormalWork::new(kind, principal), value));
        }
    }
    Ok((entries, review))
}

pub async fn fetch_normal_work(db: &DbHandle, now_ms: i64) -> Value {
    let (known, seen) = tokio::join!(registered(db), suggestions(db));
    let ((entries, review), seen) = match (known, seen) {
        (Ok(known), Ok(seen)) => (known, seen),
        (Err(reason), _) | (_, Err(reason)) => return db.not_measured("governance", ENDPOINT, &reason),
    };
    let mut open: Vec<&Suggestion> =
        seen.iter().filter(|s| !entries.iter().any(|(work, _)| *work == s.work)).collect();
    open.sort_by_key(|s| (!s.likely_normal(now_ms), std::cmp::Reverse(s.alerts)));
    let account = |work: &NormalWork| {
        json!({ "kind": work.kind.as_str(), "principal": work.principal, "person": work.principal.contains('@') })
    };
    let with = |mut base: Value, more: Value| {
        if let (Some(base), Value::Object(more)) = (base.as_object_mut(), more) {
            base.extend(more);
        }
        base
    };
    json!({
        "measurement_status": "measured",
        "look_back_days": LOOK_BACK_DAYS,
        "reviewed_at_ms": review["at_ms"],
        "registered": entries.iter().map(|(work, saved)| with(account(work), json!({
            "at_ms": saved["at_ms"], "actor_id": saved["actor_id"], "actor_name": saved["actor_name"],
        }))).collect::<Vec<_>>(),
        "suggestions": open.iter().map(|s| with(account(&s.work), json!({
            "alerts": s.alerts, "first_ms": s.first_ms, "last_ms": s.last_ms,
            "operation": s.operation, "resource": s.resource, "likely_normal": s.likely_normal(now_ms), "sensitive": s.sensitive,
            "new_account": now_ms - s.first_ms < KNOWN_AFTER_MS,
        }))).collect::<Vec<_>>(),
    })
}

/// Why nothing was saved.
#[derive(Debug, PartialEq, Eq)]
pub enum NormalWorkRefusal {
    /// An asked account did not do this kind of work lately, so there is nothing to register.
    NotSeen,
    Database(String),
}

/// Registers or removes `items`. The answer is the number of entries that changed.
pub async fn save_normal_work(
    db: &DbHandle,
    items: &[NormalWork],
    register: bool,
    by: SwitchedBy<'_>,
) -> Result<i64, NormalWorkRefusal> {
    if register && !items.is_empty() {
        let seen = suggestions(db).await.map_err(NormalWorkRefusal::Database)?;
        if items.iter().any(|item| !seen.iter().any(|s| s.work == *item)) {
            return Err(NormalWorkRefusal::NotSeen);
        }
    }
    db.save_counted(&save_normal_work_sql(items, register, by)).await.map_err(NormalWorkRefusal::Database)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    const PIPELINE: &str = "11111111-2222-3333-4444-555555555555";

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn suggestions_come_from_alerts_and_only_they_can_be_registered() {
        let graph = TestGraph::create("normal_work", &[], &[]).await;
        graph
            .run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now())")
            .await;
        let now_ms = 1_798_000_000_000_i64;
        let alert = async |id: &str, control: &str, actor: &str, days_ago: i64, more: &str| {
            let at = crate::repos::evidence::report_schedules::format_utc_rfc3339(now_ms / 1000 - days_ago * 86_400);
            let value = json!({
                "surface": "mandatory_monitoring_observer", "category": control, "detected_at": at,
                "observation": format!("text [actor={actor}; op=Microsoft.Web/sites/write{more}]"), "resource": "/r/app",
            });
            let value = pg_quote_literal(&value.to_string());
            graph.run(&format!("INSERT INTO state_kv VALUES ('runtime:operational-alert:{id}', {value})")).await;
        };
        alert("1", "fdai.mon.al-10", &PIPELINE.to_uppercase(), 9, "; suppressed_duplicates=4").await;
        alert("2", "fdai.mon.al-14", PIPELINE, 1, "").await;
        alert("3", "fdai.mon.al-06", PIPELINE, 9, "; suppressed_duplicates=9").await;
        alert("4", "fdai.mon.al-21", "someone@example.com", 9, "; suppressed_duplicates=9").await;
        alert("5", "fdai.mon.al-21", "22222222-2222-3333-4444-555555555555", 1, "; suppressed_duplicates=9").await;
        let taker = "33333333-2222-3333-4444-555555555555";
        let value = json!({
            "surface": "mandatory_monitoring_observer", "category": "fdai.mon.al-10", "resource": "/r/app",
            "detected_at": crate::repos::evidence::report_schedules::format_utc_rfc3339(now_ms / 1000 - 9 * 86_400),
            "observation": format!("text [actor={taker}; op=Microsoft.ManagedIdentity/x/write; suppressed_duplicates=3]"),
        });
        graph.run(&format!("INSERT INTO state_kv VALUES ('runtime:operational-alert:8', {})", pg_quote_literal(&value.to_string()))).await;
        // No account, no kind of work, and an alert of another service.
        alert("6", "fdai.mon.al-10", "unknown-caller", 9, "").await;
        alert("7", "fdai.mon.al-07", PIPELINE, 9, "").await;

        let shown = fetch_normal_work(&graph.db, now_ms).await;
        let first = &shown["suggestions"][0];
        assert_eq!((&first["kind"], &first["principal"], &first["alerts"]), (&json!("deploy"), &json!(PIPELINE), &json!(6)));
        assert_eq!((&first["operation"], &first["resource"]), (&json!("Microsoft.Web/sites/write"), &json!("/r/app")));
        let ticked: Vec<bool> = shown["suggestions"].as_array().expect("list").iter().map(|s| s["likely_normal"] == true).collect();
        assert_eq!(ticked, [true, false, false, false, false]);

        let writer = graph.writable();
        let by = SwitchedBy { id: "account-1", name: Some("a@example.com") };
        let deploy = NormalWork::new(WorkKind::Deploy, PIPELINE);
        let unseen = NormalWork::new(WorkKind::DiskExport, PIPELINE);
        assert_eq!(save_normal_work(&writer, &[deploy.clone(), unseen], true, by).await, Err(NormalWorkRefusal::NotSeen));
        assert_eq!(save_normal_work(&writer, &[deploy.clone()], true, by).await, Ok(1));
        let shown = fetch_normal_work(&graph.db, now_ms).await;
        assert_eq!(shown["registered"][0]["actor_name"], "a@example.com");
        assert_eq!(shown["suggestions"].as_array().map(Vec::len), Some(4));
        assert!(shown["reviewed_at_ms"].is_i64());
        assert_eq!(save_normal_work(&writer, &[deploy], false, by).await, Ok(1));
        assert_eq!(fetch_normal_work(&graph.db, now_ms).await["registered"], json!([]));
        graph.remove().await;
    }
}
