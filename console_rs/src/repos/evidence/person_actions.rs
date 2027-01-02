// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What people did in this Console, read from the records that their changes left.
//!
//! The records stay where they are, and nothing here writes. Some are part of the audit log, where each
//! entry holds the hash of the one before it. The others are ordinary records, and every row says which
//! kind it is. One act can have left records in two places. Only one of them is read, and the audit log
//! goes first. A row holds the names of settings and never their values.

use std::collections::BTreeMap;

use fdai_adapter_postgres::pg_quote_literal;
use fdai_http_runtime::{
    monitoring_settings::{AZURE_CHANGE_KEY_PREFIX, MONITORING_CHANGE_KEY_PREFIX},
    normal_work::NORMAL_WORK_CHANGE_KEY_PREFIX,
    rule_switch::RULE_CHANGE_KEY_PREFIX,
};
use serde_json::{json, Value};

use super::humanize_remediation_action_ko;
use crate::domains::chat::question_labels::alert_category_names;
use crate::db::{cell_i64, cell_str, quote_like_contains, DbHandle};

mod labels;
pub(crate) use labels::AREAS;
use labels::{label_of, Label};

/// Acts of one person of one kind belong to one row while no pause is longer than this.
const SAME_WORK_MS: i64 = 60_000;
const LISTED_ACTS: usize = 50;
const KINDS_READ: usize = 20_000;
pub(crate) const MOST_ROWS: usize = 500;

/// Records of FDAI itself, copies of a record that is read elsewhere, and what only concerns the own view
/// of a person. A question in the chat has its own screen.
const LEFT_OUT: &str = "^(chat_|live_cve_feed|external_exposure_poll$|vulnerability_list_renewal$|vulnerability_package[.]|code_security_hot_\
|norns_shadow_rule_save$|resources_view_choice$|aks_observer[.](job|image|bundle)[.]|settings[.]cve_feed[.]|settings[.]models[.]t1_\
|settings[.]diagnostics[.]alias_key$|settings[.]onboarding[.]effective_scope_mirror$)|_breaker_update$";
/// Everything that is not a person. `service:` is the shared token of another service.
const NOT_A_PERSON: &str = "^(|unknown|system|scheduler|fdai|console-chat|(fdai[-.]|system:|service:).*\
|odin|thor|forseti|huginn|heimdall|var|vidar|bragi|saga|mimir|norns|njord|freyr|loki|muninn)$";
/// Entries of the audit log that Core wrote for a person.
const CHAINED: &str = "'governance.monitoring_setting_changed', 'governance.azure_setting_changed', 'governance.normal_work_changed', \
'governance.changes_stopped', 'governance.changes_allowed', 'governance.action_mode_shadow', 'governance.action_mode_enforce', 'governance.action_mode_override', \
'governance.draft_used', 'governance.draft_discarded', 'governance.rule_withdrawn', 'governance.budget_set', 'governance.budget_removed', \
'governance.objective_set', 'governance.objective_removed', 'governance.python_task_stored', 'governance.python_schedule_set', \
'governance.python_schedule_stopped', 'hil.approved', 'hil.rejected'";

#[derive(Clone, Debug, Default)]
pub(crate) struct Asked {
    /// Hours to look back. `None` is everything.
    pub hours: Option<i64>,
    pub area: String,
    /// One account, or several with a comma between them.
    pub person: String,
    pub q: String,
    /// Accounts whose name matches `q`.
    pub accounts: Vec<String>,
    /// Kinds of alerts whose name matches `q`.
    pub alert_kinds: Vec<String>,
    pub before: Option<(i64, String)>,
    pub limit: usize,
    /// One row for each act, as the export needs it.
    pub each: bool,
}

/// `<time>~<id>` of the last row of a page.
pub(crate) fn parse_cursor(raw: &str) -> Option<(i64, String)> {
    let (at, id) = raw.split_once('~')?;
    let is_id = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
    is_id.then(|| at.parse().ok().map(|at| (at, id.to_string())))?
}

/// Every act once: `id, at_ms, actor, name, kind, topic, choice, what, resource, reason, seq`.
fn acts_sql(asked: &Asked) -> String {
    let since = asked.hours.map(|hours| format!("now() - interval '{hours} hours'"));
    let after = |column: &str| since.as_ref().map(|at| format!(" AND {column} > {at}")).unwrap_or_default();
    let ms = |column: &str| format!("floor(extract(epoch FROM {column}) * 1000)::bigint");
    let (kv, log, made, started) = (after("k.updated_at"), after("a.created_at"), after("created_at"), after("started_at"));
    let (updated, created) = (ms("k.updated_at"), ms("a.created_at"));
    let (monitoring, azure, work, rule) = (
        pg_quote_literal(MONITORING_CHANGE_KEY_PREFIX),
        pg_quote_literal(AZURE_CHANGE_KEY_PREFIX),
        pg_quote_literal(NORMAL_WORK_CHANGE_KEY_PREFIX),
        pg_quote_literal(RULE_CHANGE_KEY_PREFIX),
    );
    // What the setting records of the Console and their copies in the audit log say.
    let setting = |v: &str| format!(
        "COALESCE({v}->>'kind', ''), COALESCE({v}->>'phase', CASE WHEN COALESCE({v}->>'kept', {v}->>'registered') = 'false' THEN 'off' ELSE 'on' END), \
         COALESCE({v}->>'principal', {v}->>'name', ''), '', ''"
    );
    let own = setting("k.value");
    let copied = setting("a.entry");
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a constant, a number or a quoted literal
    format!(
        "noted AS MATERIALIZED (SELECT k.key, k.value, k.updated_at, k.value->>'action_kind' AS kind, COALESCE(k.value->>'key', '') AS about, \
             COALESCE(k.value->>'idempotency_key', '') AS once, COALESCE(k.value->>'actor', '') AS actor, \
             COALESCE((k.value->>'recorded_epoch_s')::bigint * 1000, {updated}) AS at_ms \
           FROM state_kv k WHERE k.key LIKE 'console-audit:%'{kv}), \
         azure AS MATERIALIZED (SELECT k.value->>'actor_id' AS actor, (k.value->>'at_ms')::bigint AS at_ms \
           FROM state_kv k WHERE starts_with(k.key, {azure}){kv}), \
         acts(id, at_ms, actor, name, kind, topic, choice, what, resource, reason, seq) AS ( \
         SELECT n.key, n.at_ms, n.actor, COALESCE(NULLIF(n.value->>'actor_name', ''), t.value->>'actor_name', ''), n.kind, \
             CASE WHEN n.about LIKE 'settings:env:%' THEN substring(n.about from '[^:]+$') ELSE '' END, \
             CASE WHEN n.kind IN ('operations.hil.decision', 'settings.iam.decision') THEN COALESCE(t.value->>'decision', '') \
                  WHEN n.about LIKE 'settings:iam:%' THEN COALESCE(t.value->>'role', t.value->>'requested_role', '') ELSE '' END, \
             CASE WHEN n.kind = 'operations.hil.decision' THEN COALESCE(p.value->>'action_type', '') \
                  WHEN n.about LIKE 'runtime:operational-alert:%' THEN COALESCE(t.value->>'category', '') || chr(31) || COALESCE(NULLIF(t.value->>'vector', ''), t.value->>'title', '') \
                  WHEN n.about LIKE 'settings:iam:%' THEN COALESCE(NULLIF(t.value->>'target_name', ''), NULLIF(t.value->>'target_username', ''), \
                      NULLIF(t.value->>'display_name', ''), NULLIF(t.value->>'requester_name', ''), t.value->>'subject_id', '') \
                  WHEN n.about LIKE 'runtime:alert-mute:%' THEN COALESCE(t.value->>'account_label', '') \
                  WHEN n.about LIKE 'operator-state:governance:exemption:%' THEN COALESCE(t.value->>'rule_id', '') \
                  WHEN n.about LIKE 'runtime:other-installation-confirmed:%' THEN COALESCE(t.value->>'group', '') \
                  WHEN n.about LIKE 'settings:env:%' OR n.about LIKE 'runtime:alert-delivery:%' OR n.about LIKE '%:v1' THEN '' ELSE COALESCE(n.value->>'target', substring(n.about from '[^:]+$'), '') END, \
             CASE WHEN n.about LIKE 'runtime:operational-alert:%' THEN COALESCE(t.value->>'resource', '') \
                  WHEN n.kind = 'operations.hil.decision' THEN COALESCE(p.value->'action'->>'target_resource_ref', '') ELSE '' END, \
             CASE WHEN n.kind IN ('operations.hil.decision', 'settings.iam.decision') THEN COALESCE(t.value->>'reason', '') ELSE '' END, \
             NULL::bigint \
           FROM noted n \
           LEFT JOIN state_kv t ON t.key = n.about AND n.about ~ '^(runtime:(operational-alert|alert-mute|other-installation-confirmed):|settings:iam:|console_v1:operations:hil_decision:|operator-state:governance:exemption:)' \
           LEFT JOIN state_kv p ON n.kind = 'operations.hil.decision' AND p.key = 'hil_park:' || (t.value->>'approval_id') \
           WHERE n.kind !~ '{LEFT_OUT}' \
             AND NOT (n.kind LIKE 'settings.logs.%' AND EXISTS (SELECT 1 FROM azure z WHERE z.actor = n.actor AND abs(z.at_ms - n.at_ms) < 5000)) \
             AND NOT (n.kind LIKE 'settings.environment.%' AND EXISTS (SELECT 1 FROM noted o WHERE o.kind NOT LIKE 'settings.environment.%' \
                  AND o.once <> '' AND o.once = regexp_replace(n.once, ':[A-Z0-9_]+$', ''))) \
         UNION ALL SELECT k.key, (k.value->>'at_ms')::bigint, COALESCE(k.value->>'actor_id', ''), COALESCE(k.value->>'actor_name', ''), \
             CASE WHEN starts_with(k.key, {work}) THEN 'governance.normal_work_changed' \
                  WHEN starts_with(k.key, {azure}) THEN 'governance.azure_setting_changed' ELSE 'governance.monitoring_setting_changed' END, {own}, NULL \
           FROM state_kv k WHERE (starts_with(k.key, {monitoring}) OR starts_with(k.key, {azure}) OR starts_with(k.key, {work})) \
             AND k.value->'audit_seq' IS NULL{kv} \
         UNION ALL SELECT k.key, (k.value->>'at_ms')::bigint, COALESCE(k.value->>'actor_id', ''), COALESCE(k.value->>'actor_name', ''), \
             'governance.rule_switched', '', CASE WHEN k.value->>'after' = 'true' THEN 'on' ELSE 'off' END, COALESCE(k.value->>'rule_id', ''), '', '', NULL \
           FROM state_kv k WHERE starts_with(k.key, {rule}){kv} \
         UNION ALL SELECT k.key, (k.value->>'at_ms')::bigint, COALESCE(k.value->>'actor_id', ''), COALESCE(k.value->>'actor_name', ''), \
             CASE WHEN k.key LIKE 'change-record:%' THEN 'change.' ELSE 'change_history.' END || COALESCE(k.value->>'action', ''), '', \
             COALESCE(k.value->>'mode', ''), COALESCE(k.value->>'subject_id', ''), '', COALESCE(k.value->>'reason', ''), NULL \
           FROM state_kv k WHERE (k.key LIKE 'change-record:%' OR k.key LIKE 'change-history-record:%'){kv} \
         UNION ALL SELECT 'audit:' || a.seq, CASE WHEN a.entry->>'at_ms' ~ '^[0-9]{{13}}$' THEN (a.entry->>'at_ms')::bigint ELSE {created} END, \
             COALESCE(NULLIF(a.entry->>'approver', ''), NULLIF(a.entry->>'actor_id', ''), a.actor), COALESCE(a.entry->>'actor_name', ''), a.action_kind, {copied}, a.seq \
           FROM audit_log a WHERE a.action_kind IN ('governance.monitoring_setting_changed', 'governance.azure_setting_changed', 'governance.normal_work_changed'){log} \
         UNION ALL SELECT 'audit:' || a.seq, {created}, \
             COALESCE(NULLIF(a.entry->>'approver', ''), a.actor), '', a.action_kind, '', '', \
             COALESCE(a.entry->>'action_type', a.entry->>'scope', a.entry->>'schedule_id', ''), COALESCE(a.entry->>'resource_ref', ''), COALESCE(a.entry->>'reason', ''), a.seq \
           FROM audit_log a WHERE a.action_kind IN ({CHAINED}) \
             AND a.action_kind NOT IN ('governance.monitoring_setting_changed', 'governance.azure_setting_changed', 'governance.normal_work_changed') \
             AND NOT EXISTS (SELECT 1 FROM state_kv d WHERE a.action_kind LIKE 'hil.%' \
                  AND d.key = 'console-audit:operations.hil.decision:console_v1:operations:hil_decision:' || (a.entry->>'approval_id')){log} \
         UNION ALL SELECT 'finding:' || adjudication_id, {}, COALESCE(actor_oid, ''), '', 'code_security.decision', '', decision, issue_id, '', COALESCE(rationale, ''), NULL \
           FROM code_security_adjudication WHERE true{made} \
         UNION ALL SELECT 'fix:' || pack_id, {}, COALESCE(actor_oid, ''), '', 'code_security.fix_prepared', '', '', group_id, '', '', NULL \
           FROM code_security_remediation_pack WHERE true{made} \
         UNION ALL SELECT 'scan:' || run_id, {}, COALESCE(actor_oid, ''), '', 'code_security.scan', '', '', repo_id, '', '', NULL \
           FROM code_security_scan_run WHERE trigger_kind = 'manual'{started}), \
         people AS (SELECT * FROM acts WHERE lower(actor) !~ '{NOT_A_PERSON}')",
        ms("created_at"),
        ms("created_at"),
        ms("started_at"),
    )
}

/// The search looks into what a row shows.
fn text_match(asked: &Asked) -> String {
    let q = asked.q.trim();
    if q.is_empty() {
        return String::from("true");
    }
    let like = quote_like_contains(q);
    let accounts: Vec<String> = asked.accounts.iter().map(|id| pg_quote_literal(&id.to_ascii_lowercase())).collect();
    let by_name = if accounts.is_empty() { String::new() } else { format!(" OR lower(actor) IN ({})", accounts.join(", ")) };
    let kinds: Vec<String> = asked.alert_kinds.iter().map(|kind| pg_quote_literal(kind)).collect();
    let by_kind = if kinds.is_empty() { String::new() } else { format!(" OR (what LIKE '%' || chr(31) || '%' AND split_part(what, chr(31), 1) IN ({}))", kinds.join(", ")) };
    format!("(concat_ws(' ', actor, name, what, resource, reason) ILIKE {like}{by_name}{by_kind})")
}

fn accounts_of(person: &str) -> Vec<String> {
    person.split(',').map(|one| one.trim().to_ascii_lowercase()).filter(|one| !one.is_empty()).collect()
}

fn person_match(asked: &Asked) -> String {
    let accounts: Vec<String> = accounts_of(&asked.person).iter().map(|one| pg_quote_literal(one)).collect();
    if accounts.is_empty() { String::from("true") } else { format!("lower(actor) IN ({})", accounts.join(", ")) }
}

/// The kinds of alerts that have `q` in their name. An alert record holds only the code of its kind.
async fn alert_kinds_named(db: &DbHandle, q: &str) -> Result<Vec<String>, String> {
    let sql = "SELECT DISTINCT value->>'category' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
    let kinds = db.query_single_readonly(sql).await?.rows.into_iter().map(|row| cell_str(&row, 0));
    let has = |kind: &String| {
        let (ko, en) = alert_category_names(kind);
        ko.to_lowercase().contains(q) || en.to_lowercase().contains(q)
    };
    Ok(kinds.filter(|kind| !kind.is_empty()).filter(has).collect())
}

const SORT: &str = "kind || '|' || choice || '|' || topic";

struct Found {
    sort: String,
    label: Label,
    actor: String,
    name: String,
    /// How many match, by their text or by the words of their label.
    count: i64,
    by_label: bool,
}

/// The rows of one page, and how many acts there are in each area and of each person.
pub(crate) async fn fetch_person_actions(db: &DbHandle, asked: &Asked) -> Result<Value, String> {
    let acts = acts_sql(asked);
    let q = asked.q.trim().to_lowercase();
    let mut asked = asked.clone();
    if !q.is_empty() {
        asked.alert_kinds = alert_kinds_named(db, &q).await?;
    }
    let asked = &asked;
    let accounts = accounts_of(&asked.person);
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=the conditions are built from constants and quoted literals
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the conditions are built from constants and quoted literals
    let sql = format!(
        "WITH {acts} SELECT kind, choice, topic, actor, max(name), count(*), count(*) FILTER (WHERE {}) FROM people GROUP BY 1, 2, 3, 4 LIMIT {KINDS_READ}",
        text_match(asked)
    );
    let read = db.query_single_readonly(&sql).await?;
    let found: Vec<Found> = read
        .rows
        .iter()
        .map(|row| {
            let (kind, choice, topic) = (cell_str(row, 0), cell_str(row, 1), cell_str(row, 2));
            let label = label_of(&kind, &choice, &topic);
            let by_label = !q.is_empty() && label.has(&q);
            let count = cell_i64(row, if by_label { 5 } else { 6 }).unwrap_or(0);
            Found { sort: format!("{kind}|{choice}|{topic}"), label, actor: cell_str(row, 3), name: cell_str(row, 4), count, by_label }
        })
        .collect();
    let is_person = |one: &&Found| accounts.is_empty() || accounts.contains(&one.actor.to_ascii_lowercase());
    let is_area = |one: &&Found| asked.area.is_empty() || asked.area == one.label.area;
    let mut areas: BTreeMap<&str, i64> = BTreeMap::new();
    for one in found.iter().filter(is_person) {
        *areas.entry(one.label.area).or_default() += one.count;
    }
    let mut people: BTreeMap<String, (i64, &str)> = BTreeMap::new();
    for one in found.iter().filter(is_area).filter(|one| one.count > 0) {
        let known = people.entry(one.actor.to_lowercase()).or_default();
        *known = (known.0 + one.count, if known.1.is_empty() { &one.name } else { known.1 });
    }
    let mut people: Vec<Value> = people.into_iter().map(|(actor, (count, name))| person_row(&actor, name, json!({ "count": count }))).collect();
    people.sort_by_key(|one| std::cmp::Reverse(one["count"].as_i64()));
    let total: i64 = found.iter().filter(is_person).filter(is_area).map(|one| one.count).sum();

    let quoted = |rows: &mut dyn Iterator<Item = &Found>| {
        let mut sorts: Vec<&str> = rows.map(|one| one.sort.as_str()).collect();
        sorts.sort_unstable();
        sorts.dedup();
        let sorts: Vec<String> = sorts.into_iter().map(pg_quote_literal).collect();
        if sorts.is_empty() { String::from("NULL") } else { sorts.join(", ") }
    };
    let mut wanted = vec![person_match(asked)];
    if !asked.area.is_empty() {
        wanted.push(format!("{SORT} IN ({})", quoted(&mut found.iter().filter(is_area))));
    }
    if !q.is_empty() {
        wanted.push(format!("({} OR {SORT} IN ({}))", text_match(asked), quoted(&mut found.iter().filter(|one| one.by_label))));
    }
    let wanted = wanted.join(" AND ");
    let limit = asked.limit.clamp(1, MOST_ROWS);
    let page = asked.before.as_ref().map_or_else(
        || String::from("true"),
        |(at, id)| format!("(max(at_ms), md5(min(id))) < ({at}, {})", pg_quote_literal(id)),
    );
    let pause = if asked.each { -1 } else { SAME_WORK_MS };
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=the conditions are built from constants and quoted literals
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the conditions are built from constants and quoted literals
    let sql = format!(
        "WITH {acts}, \
         marked AS (SELECT *, CASE WHEN at_ms - lag(at_ms) OVER same <= {pause} THEN 0 ELSE 1 END AS starts FROM people WHERE {wanted} \
             WINDOW same AS (PARTITION BY lower(actor), kind, choice, topic, seq IS NULL ORDER BY at_ms, id)), \
         grouped AS (SELECT *, sum(starts) OVER (PARTITION BY lower(actor), kind, choice, topic, seq IS NULL ORDER BY at_ms, id) AS part FROM marked) \
         SELECT max(at_ms), md5(min(id)), max(actor), max(name), max(kind), max(choice), max(topic), count(*), max(seq), min(at_ms), \
             (jsonb_agg(jsonb_build_object('id', id, 'at_ms', at_ms, 'what', left(what, 300), 'resource', left(resource, 500), 'reason', left(reason, 500), 'seq', seq) \
                 ORDER BY at_ms DESC, id))::text \
         FROM grouped GROUP BY lower(actor), kind, choice, topic, seq IS NULL, part HAVING {page} \
         ORDER BY 1 DESC, 2 DESC LIMIT {}",
        limit + 1
    );
    let read = db.query_single_readonly(&sql).await?;
    let has_more = read.rows.len() > limit;
    let rows: Vec<Value> = read.rows.iter().take(limit).map(|row| shown(row)).collect();
    let next = has_more.then(|| rows.last().and_then(|row| row["cursor"].as_str()).map(String::from)).flatten();
    Ok(json!({
        "measurement_status": "measured", "rows": rows, "next": next, "total": total, "areas": areas, "people": people,
        "is_complete": found.len() < KINDS_READ,
    }))
}

fn person_row(actor: &str, name: &str, mut row: Value) -> Value {
    // An older record names the program that saved it. That this was a person is all it tells.
    row["actor"] = json!(actor);
    row["is_named"] = json!(crate::people_names::account_of(actor).is_some() || !name.is_empty());
    if !name.is_empty() && !name.eq_ignore_ascii_case(actor) {
        row["actor_name"] = json!(name);
    }
    row
}

fn shown(row: &[Option<String>]) -> Value {
    let (at, id) = (cell_i64(row, 0).unwrap_or(0), cell_str(row, 1));
    let (kind, choice, topic) = (cell_str(row, 4), cell_str(row, 5), cell_str(row, 6));
    let label = label_of(&kind, &choice, &topic);
    let is_action = matches!(kind.as_str(), "operations.hil.decision" | "hil.approved" | "hil.rejected" | "governance.action_mode_shadow" | "governance.action_mode_enforce" | "governance.action_mode_override");
    let mut acts: Vec<Value> = serde_json::from_str(&cell_str(row, 10)).unwrap_or_default();
    let count = cell_i64(row, 7).unwrap_or(0);
    acts.truncate(LISTED_ACTS);
    for act in &mut acts {
        let what = act["what"].as_str().unwrap_or_default().to_string();
        act["what"] = if let Some((category, own)) = what.split_once('\u{1f}') {
            let (ko, en) = alert_category_names(category);
            // A kind without a name of its own is better told by the title of the alert.
            if category.is_empty() || ko == category { json!({ "ko": own, "en": own }) } else { json!({ "ko": ko, "en": en }) }
        } else if is_action && !what.is_empty() {
            json!({ "ko": humanize_remediation_action_ko(&what), "en": what })
        } else {
            json!({ "ko": what, "en": what })
        };
        if act["reason"].as_str().is_some_and(crate::domains::settings::contains_secret_pattern) {
            act["reason"] = Value::Null;
            act["reason_hidden"] = json!(true);
        }
    }
    person_row(&cell_str(row, 2), &cell_str(row, 3), json!({
        "cursor": format!("{at}~{id}"), "id": id, "at_ms": at, "from_ms": cell_i64(row, 9), "kind": kind, "area": label.area,
        "title": { "ko": label.ko, "en": label.en }, "count": count, "acts": acts,
        "is_chained": row.get(8).is_some_and(Option::is_some),
    }))
}

#[cfg(test)]
#[path = "person_actions/tests.rs"]
mod tests;
