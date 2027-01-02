// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the lookups of an `EvidencePlan` as fixed read-only statements.
//!
//! The plan says which source, which names and which period. Every statement is written here, and a
//! value from the plan reaches it only as a quoted literal. A result always says how many records
//! match in total and how many of them it lists, so an answer never presents a part as the whole.

mod access;
mod agent_log;
mod alerts;
mod estate;
mod governance;
mod graph;
mod history;
mod jobs;
mod notes;
mod operations;
mod properties;
mod rule_names;
mod usage;
mod vulnerabilities;
pub mod waf;

pub use agent_log::{agent_named, AGENT_DUTIES};
pub use history::log_line_period;

use super::*;
pub use notes::operating_notes;
use crate::domains::chat::question_labels::ARM_TYPES;
use fdai_domain_core::ag_ui_surface::{ChangeBucket, GraphEdgeInput};
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlanCatalog, PlanSubscription};

/// Rows listed by name: what one answer can show. The total and the complete counts are always given with them.
const LISTED_ROWS: usize = 40;

/// One measured line of a metric, for the chart under the answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LookupSeries {
    pub resource: String,
    pub metric: String,
    /// The unit as Azure names it, or empty when the name of the metric says it.
    pub unit: String,
    /// How many resources were measured, when only the first ones are here.
    pub of: usize,
    /// Start of the time slot (Korean time) and the average in it.
    pub points: Vec<(String, f64)>,
}

/// The activity log is stored without emails. This stands where the email of a person was.
pub const HIDDEN_PERSON: &str = "[REDACTED:EMAIL]";

/// One listed act of a person whose email is not stored.
#[derive(Clone, Debug, Default)]
pub struct UnnamedAct {
    /// Its line in the record.
    pub line: String,
    pub target: String,
    pub operation: String,
    /// The exact times of the newest ones, which find the act in the activity log of Azure.
    pub at: Vec<String>,
    pub times: i64,
}

/// The acts of people whose names the store does not hold.
#[derive(Clone, Debug, Default)]
pub struct UnnamedActs {
    pub listed: Vec<UnnamedAct>,
    /// What the record says about all of them together, and how many acts that are.
    pub summary: String,
    pub total: i64,
}

#[derive(Clone, Debug, Default)]
pub struct LookupResult {
    pub source: String,
    /// What was read, in words: source, target and period.
    pub what: String,
    /// `None` when the read failed: that is neither zero nor an answer.
    pub total: Option<i64>,
    /// The period lies before the first record, so nothing can be said about it. This is no zero.
    pub before_records: bool,
    /// Nothing has the name that was asked for, so there is no count. This is neither zero nor a failure.
    pub name_not_found: bool,
    pub listed: usize,
    /// Entries that earlier answers already showed, so they are not listed again.
    pub skipped: i64,
    pub lines: Vec<String>,
    /// Names and identifiers in the lines. An answer may use them.
    pub identifiers: Vec<String>,
    /// Newest observation time (ISO, UTC) of exactly these records.
    pub observed_at: String,
    /// When events were counted (ISO, UTC). Empty for a state, which is as old as its collection.
    pub counted_at: String,
    pub series: Vec<LookupSeries>,
    /// The steps of one connection, as Core found them, for the drawing under the answer.
    pub way: serde_json::Value,
    /// The log query that gave these lines, so that a person can save it for the next time.
    pub log_query: serde_json::Value,
    /// The tables and the program of a calculation, for the card under the answer.
    pub sheet: serde_json::Value,
    /// The records exist, but none of them holds the settings, or the split of a cost, that was asked for.
    pub settings_unheld: bool,
    /// Every asked setting or connection of every resource is in the lines, so nothing of it is left to read.
    pub settled: bool,
    /// Every subscription that these records stand for was read from Azure lately.
    pub all_read: bool,
    /// Nothing is missing among the links that say what uses these resources.
    pub links_hold: bool,
    /// The state or the settings of these resources were not read from Azure lately, so they can have changed.
    pub is_late: bool,
    /// The records themselves name a confirmed cause.
    pub cause_recorded: bool,
    /// Counts per group, largest first, for the bars under the answer.
    pub groups: Vec<(String, i64)>,
    /// The totals in words, Korean and English, for the turn in which no model writes about the records.
    pub totals: Vec<(String, String)>,
    /// Links that were followed, for the relationship drawing.
    pub links: Vec<GraphEdgeInput>,
    pub change_buckets: Vec<ChangeBucket>,
    pub period_ko: String,
    pub period_en: String,
    /// Azure resource ids the names stand for, in the order of the lines.
    pub resource_ids: Vec<String>,
    /// The FDAI agent that wrote these records, when they are the records of one agent.
    pub agent: &'static str,
    pub unnamed: UnnamedActs,
}

/// The counts of each severity as one line, worst first. Rows with the same severity are added up.
pub(super) fn severity_totals(before: (&str, &str), rows: &[(String, i64)]) -> Option<(String, String)> {
    const NAMES: [(&str, &str); 4] = [("critical", "긴급"), ("high", "높음"), ("medium", "보통"), ("low", "낮음")];
    let of = |key: &str| rows.iter().filter(|(name, _)| name == key).map(|(_, n)| n).sum::<i64>();
    let known: Vec<(&str, &str, i64)> = NAMES.iter().map(|(en, ko)| (*ko, *en, of(en))).filter(|(_, _, n)| *n > 0).collect();
    let rest = rows.iter().map(|(_, n)| n).sum::<i64>() - known.iter().map(|(_, _, n)| n).sum::<i64>();
    let rest = (rest > 0).then_some(("기타", "other", rest));
    let known: Vec<_> = known.into_iter().chain(rest).collect();
    let words = |english: bool| known.iter().map(|(ko, en, n)| format!("{} {n}", if english { en } else { ko })).collect::<Vec<_>>().join(", ");
    (!known.is_empty()).then(|| (format!("{}{}", before.0, words(false)), format!("{}{}", before.1, words(true))))
}

impl LookupResult {
    pub(super) fn new(lookup: &EvidenceLookup, what: impl Into<String>) -> Self {
        Self { source: lookup.source.clone(), what: what.into(), ..Self::default() }
    }

    pub(crate) fn identifier(&mut self, raw: &str) {
        let raw = raw.trim();
        if raw.len() >= 2 && !self.identifiers.iter().any(|x| x == raw) {
            self.identifiers.push(raw.to_string());
        }
    }

    pub(crate) fn failed(mut self) -> Self {
        self.total = None;
        self.lines = vec![String::from(
            "The read failed. This is not zero: say that this record could not be read now.",
        )];
        self
    }

    /// The time that the answer holds for. The newest event says nothing about when they were counted.
    #[must_use]
    pub fn as_of(&self) -> &str {
        if self.counted_at.is_empty() { &self.observed_at } else { &self.counted_at }
    }

    /// Whether every entry that was counted is listed.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.skipped == 0 && self.total.is_some_and(|t| usize::try_from(t).is_ok_and(|t| t <= self.listed))
    }

    /// The block for the answer model, at most `budget` characters long.
    #[must_use]
    pub fn evidence(&self, budget: usize) -> String {
        let count = match self.total {
            None if self.before_records => String::from("total=unknown (nothing was recorded yet in this period)"),
            None if self.name_not_found => String::from("no count (nothing has this name)"),
            None => String::from("total=unknown (read failed)"),
            Some(total) if self.skipped > 0 => {
                let listed = i64::try_from(self.listed).unwrap_or(0);
                let shown = self.skipped.min(total);
                format!(
                    "total={total}, already shown in earlier answers={shown}, listed below={listed}, still NOT listed={}. {}",
                    (total - shown - listed).max(0),
                    if listed == 0 { "Say that the earlier answers already showed all of them." } else { "Give the entries below with their numbers." }
                )
            }
            Some(total) if usize::try_from(total).is_ok_and(|t| t > self.listed) => format!(
                "total={total}, listed below={}, NOT listed={}",
                self.listed,
                total - i64::try_from(self.listed).unwrap_or(0)
            ),
            Some(total) => format!("total={total} (complete)"),
        };
        let time = |label: &str, at: &str| {
            if at.is_empty() { String::new() } else { format!(" | {label} {}", format_iso_utc_to_kst(at)) }
        };
        let observed = if self.counted_at.is_empty() {
            time("observed", &self.observed_at)
        } else {
            time("counted at", &self.counted_at) + &time("newest record from", &self.observed_at)
        };
        let mut out = format!("[{}] {} | {count}{observed}\n", self.source, self.what);
        let mut cut = 0_usize;
        for line in &self.lines {
            if out.chars().count() + line.chars().count() > budget {
                cut += 1;
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        if cut > 0 {
            out.push_str(&format!("({cut} further entries are left out here. Say how many of the total you show.)\n"));
        }
        out
    }
}

/// A resource that a name in the question stands for.
#[derive(Clone, Debug, Default)]
pub(super) struct Target {
    pub id: String,
    pub name: String,
}

pub(super) fn sql_list(items: &[String]) -> String {
    items
        .iter()
        .map(|x| pg_quote_literal(&x.to_ascii_lowercase()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `(lower bound, upper bound)` of the period as SQL expressions. Calendar values are Korean time, and
/// the last day is included.
pub(super) fn period(lookup: &EvidenceLookup) -> (Option<String>, Option<String>) {
    let bound = |raw: &str| pg_quote_literal(&format!("{} +09", raw.replace('T', " ")));
    let from = if !lookup.since.is_empty() {
        Some(format!("{}::timestamptz", bound(&lookup.since)))
    } else if lookup.last_minutes > 0 {
        Some(format!("now() - interval '{} minutes'", lookup.last_minutes))
    } else {
        None
    };
    let to = (!lookup.until.is_empty()).then(|| {
        let whole_day = if lookup.until.len() == 10 { " + interval '1 day'" } else { "" };
        format!("({}::timestamptz{whole_day})", bound(&lookup.until))
    });
    (from, to)
}

/// The period as a condition on `column`, starting with ` AND`, or empty.
pub(super) fn period_sql(lookup: &EvidenceLookup, column: &str) -> String {
    let (from, to) = period(lookup);
    let mut out = String::new();
    if let Some(from) = from {
        out.push_str(&format!(" AND {column} >= {from}"));
    }
    if let Some(to) = to {
        out.push_str(&format!(" AND {column} < {to}"));
    }
    out
}

/// Three columns about a record that began at `first`: when that was (ISO, UTC), whether the whole period
/// lies before it, and whether a part of the period does.
pub(super) fn record_start_sql(lookup: &EvidenceLookup, first: &str) -> String {
    let (from, to) = period(lookup);
    let or_now = |bound: Option<String>| bound.unwrap_or_else(|| String::from("now()"));
    format!(
        "to_char({first} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE({} <= {first}, {first} IS NULL), COALESCE({} < {first}, false)",
        or_now(to),
        or_now(from)
    )
}

/// When FDAI wrote its first record of any kind.
pub(super) const FIRST_RECORD_SQL: &str = "SELECT least((SELECT min(created_at) FROM audit_log), \
     (SELECT min(CASE WHEN canonical_opened_at ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' THEN canonical_opened_at::timestamptz END) \
      FROM operator_incident_projection))";

/// A count of zero for a time in which nothing was recorded yet is no zero, and a count for a period that
/// began earlier than the record is not one of the whole period. `first_sql` reads the begin of the record.
pub(super) async fn note_record_start(db: &DbHandle, lookup: &EvidenceLookup, result: &mut LookupResult, first_sql: &str, record: &str) {
    if period(lookup) == (None, None) || result.total.is_none() {
        return;
    }
    // fdai-ignore: fdai.rust.sql-format-string reason=the bounds are quoted literals and the rest is constant
    let sql = format!("SELECT {} FROM ({first_sql}) l(first)", record_start_sql(lookup, "l.first"));
    let Ok(read) = db.query_single_readonly(&sql).await else { return };
    let Some(row) = read.rows.first() else { return };
    let start = format_iso_utc_to_kst(&cell_str(row, 0));
    if cell_str(row, 1).starts_with('t') && result.total == Some(0) {
        result.before_records = true;
        result.total = None;
        result.listed = 0;
        result.lines = vec![format!(
            "The record of {record} starts at {start}, after this period. What happened in it is UNKNOWN. Answer that it is unknown because nothing was recorded yet. Never say that there were 0."
        )];
    } else if cell_str(row, 2).starts_with('t') {
        result.lines.insert(0, format!(
            "The record of {record} starts at {start}. Every count here is SINCE THEN and not for the whole period. What happened earlier is unknown, not zero."
        ));
    }
}

pub(super) fn period_text(lookup: &EvidenceLookup) -> String {
    match (lookup.since.as_str(), lookup.until.as_str(), lookup.last_minutes) {
        ("", "", 0) => String::from("whole recorded history"),
        ("", "", minutes) if minutes % 1440 == 0 && minutes >= 2880 => format!("last {} days", minutes / 1440),
        ("", "", minutes) if minutes % 60 == 0 => format!("last {} hours", minutes / 60),
        ("", "", minutes) => format!("last {minutes} minutes"),
        (since, "", _) => format!("since {since} (Korean time)"),
        ("", until, _) => format!("until {until} (Korean time)"),
        (since, until, _) => format!("{since} to {until} (Korean time, both days included)"),
    }
}

pub(super) fn rows_total(rows: &[Vec<Option<String>>], col: usize) -> i64 {
    rows.first().and_then(|r| cell_i64(r, col)).unwrap_or(0)
}

/// `scope-x/resource-group/rg/providers/…/name` as `name (rg)`.
pub(crate) fn short_target(id: &str) -> String {
    let leaf = id.rsplit('/').next().unwrap_or(id);
    // `…/virtualmachines/vm-a/extensions/agent` is a part of `vm-a`, not a resource of its own.
    let path: Vec<&str> = id.split('/').collect();
    let leaf = &match path.iter().position(|p| *p == "providers") {
        Some(at) if path.len() >= at + 6 => {
            format!("{leaf}, which is part of {}", path[at + 3..path.len() - 2].iter().step_by(2).copied().collect::<Vec<_>>().join("/"))
        }
        _ => leaf.to_string(),
    };
    let mut parts = id.split('/');
    match (parts.nth(1), parts.next()) {
        (Some("resource-group"), Some(group)) if group != leaf => format!("{leaf} ({group})"),
        _ => leaf.to_string(),
    }
}

/// Records whose `text` holds one of the names as a whole. `vm-a` is in `rg/vm-a` and `vm-a.b`, but not in
/// `vm-a_osdisk` or `vm-a-2`, which are other resources.
fn whole_names_sql(text: &str, names: &[String]) -> String {
    let one = |name: &String| {
        let escaped: String = name
            .chars()
            .flat_map(|c| (!c.is_alphanumeric() && c.is_ascii()).then_some('\\').into_iter().chain([c]))
            .collect();
        let pattern = pg_quote_literal(&format!("(^|[^[:alnum:]_-]){escaped}($|[^[:alnum:]_-])"));
        format!("({text} ILIKE {} AND {text} ~* {pattern})", quote_like_contains(name))
    };
    format!("({})", names.iter().map(one).collect::<Vec<_>>().join(" OR "))
}

fn partial_names_sql(text: &str, names: &[String]) -> String {
    let any = names.iter().map(|n| format!("{text} ILIKE {}", quote_like_contains(n))).collect::<Vec<_>>().join(" OR ");
    format!("({any})")
}

/// The condition for the names of a lookup, and what to say about it. Only when no record of `from` (a
/// table with its conditions) has the whole name, a part of a name counts, and the answer has to say so.
pub(super) async fn name_condition(db: &DbHandle, lookup: &EvidenceLookup, from: &str, text: &str) -> (String, Option<String>) {
    let whole = whole_names_sql(text, &lookup.names);
    // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
    let found = db.query_single_readonly(&format!("SELECT EXISTS (SELECT 1 FROM {from} AND {whole})")).await;
    if found.is_ok_and(|r| r.rows.first().is_some_and(|row| cell_str(row, 0).starts_with('f'))) {
        let note = format!(
            "No record has the exact name {}. What follows only has it as a part of other names: say so, and give their full names.",
            lookup.names.join(", ")
        );
        return (partial_names_sql(text, &lookup.names), Some(note));
    }
    (whole, None)
}

/// The provider type of a resource id, such as `microsoft.network/publicipaddresses`. An id of Azure and
/// one of the inventory for the same resource give the same text. Empty when the id names no resource.
fn provider_type_sql(id: &str) -> String {
    format!(
        "(CASE WHEN {id} ILIKE '%/providers/%' THEN regexp_replace(regexp_replace(lower({id}), '^.*/providers/', ''), '(/[^/]+)/[^/]+', '\\1', 'g') \
          WHEN {id} ~* '/resource-?groups?/[^/]+/?$' THEN 'resource-group' \
          WHEN {id} ~* '^(/subscriptions/|scope-)[^/]+/?$' THEN 'subscription' ELSE '' END)"
    )
}

/// The type conditions of a lookup for records that name their target only by its id. The inventory
/// knows the provider type of every type a plan can name. With `parts`, a part of a resource, such as a
/// rule of a network security group, counts as the resource, as it does when it is asked by its name.
pub(super) fn type_condition(lookup: &EvidenceLookup, id: &str, parts: bool) -> String {
    let end = if parts { "(/|$)" } else { "$" };
    let known = |types: &[String]| {
        // The last resource of a type may be gone, and its records stay.
        let gone: Vec<String> =
            ARM_TYPES.iter().filter(|(_, kind)| types.iter().any(|t| t == kind)).map(|(arm, _)| arm.to_string()).collect();
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the types are quoted literals and the rest is constant text
        format!(
            "(SELECT COALESCE('^(' || string_agg(DISTINCT replace(p, '.', '\\.'), '|') || '){end}', '^-$') FROM (SELECT {} FROM ontology_resource t \
             WHERE t.object_type = 'Resource' AND lower(t.properties->>'type') IN ({}) UNION SELECT unnest(ARRAY[{}]::text[])) k(p))",
            provider_type_sql("t.id"), sql_list(types), sql_list(&gone)
        )
    };
    // What is attached to a resource, such as its diagnostic setting, has the path of the resource first.
    let of = |types: &[String]| {
        let own = format!("{} ~ {}", provider_type_sql(id), known(types));
        if !parts {
            return own;
        }
        let owner = provider_type_sql(&format!("regexp_replace(lower({id}), '(/providers/.*)/providers/.*$', '\\1')"));
        format!("({own} OR {owner} ~ {})", known(types))
    };
    let mut out = String::new();
    if !lookup.types.is_empty() {
        out.push_str(&format!(" AND {}", of(&lookup.types)));
    }
    if !lookup.excluded_types.is_empty() {
        out.push_str(&format!(" AND NOT {}", of(&lookup.excluded_types)));
    }
    out
}

/// The resource group in a resource id, in lower case.
pub(super) fn group_sql(id: &str) -> String {
    format!("lower(substring({id} FROM '(?i)/resource-?groups?/([^/]+)'))")
}

/// The subscriptions of a lookup as a condition on a resource id, starting with ` AND`, or empty. The inventory
/// begins an id with the scope, Azure with `/subscriptions/`, and a notice of Azure has the scope behind a colon.
/// A record that belongs to no subscription, such as an address or an account, matches none.
pub(super) fn subscription_sql(lookup: &EvidenceLookup, id: &str) -> String {
    if lookup.subscriptions.is_empty() {
        return String::new();
    }
    let scopes = sql_list(&lookup.subscriptions.iter().map(|s| s.scope.clone()).collect::<Vec<_>>());
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the scopes and ids are quoted literals and the column is fixed text
    let ids: Vec<String> = lookup.subscriptions.iter().map(|s| s.id.clone()).filter(|id| !id.is_empty()).collect();
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the scopes and ids are quoted literals and the column is fixed text
    let by_id = if ids.is_empty() { String::new() } else { format!(" OR lower({id}) LIKE '/subscriptions/%' AND lower(split_part({id}, '/', 3)) IN ({})", sql_list(&ids)) };
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the scopes and ids are quoted literals and the column is fixed text
    format!(" AND (lower(split_part({id}, '/', 1)) IN ({scopes}) OR lower(split_part({id}, ':', 2)) IN ({scopes}){by_id})")
}

/// Whether a stored id lies in the place of a lookup.
pub(crate) fn is_in_place(lookup: &EvidenceLookup, id: &str) -> bool {
    let id = id.trim_start_matches('/');
    let id = id.get(..14).filter(|start| start.eq_ignore_ascii_case("subscriptions/")).map_or(id, |_| &id[14..]);
    let mut parts = id.split('/');
    let (scope, group) = (parts.next().unwrap_or(""), parts.nth(1).unwrap_or(""));
    (lookup.subscriptions.is_empty() || lookup.subscriptions.iter().any(|s| s.scope.eq_ignore_ascii_case(scope) || s.id.eq_ignore_ascii_case(scope)))
        && (lookup.resource_groups.is_empty() || lookup.resource_groups.iter().any(|one| one.eq_ignore_ascii_case(group)))
}

/// The type and group conditions of a lookup for records that name their target by its id.
pub(super) fn target_filter(lookup: &EvidenceLookup, id: &str) -> String {
    let mut out = type_condition(lookup, id, true);
    if !lookup.resource_groups.is_empty() {
        out.push_str(&format!(" AND {} IN ({})", group_sql(id), sql_list(&lookup.resource_groups)));
    }
    out.push_str(&subscription_sql(lookup, id));
    out
}

/// The type and group filters of a lookup in words.
pub(super) fn target_filter_text(lookup: &EvidenceLookup) -> Vec<String> {
    let mut parts = Vec::new();
    if !lookup.types.is_empty() {
        parts.push(format!("resources of type {}", lookup.types.join(", ")));
    }
    if !lookup.excluded_types.is_empty() {
        parts.push(format!("everything but resources of type {}", lookup.excluded_types.join(", ")));
    }
    parts.extend(lookup.resource_groups.iter().map(|g| format!("resource group {g}")));
    parts.extend(lookup.subscriptions.iter().map(|s| format!("subscription {}", s.name)));
    parts
}

/// The filters of the plan that a source does not apply. An ignored filter that nobody mentions turns the
/// count of everything, or of the few listed lines, into the answer to a narrower question.
fn unread_filters(lookup: &EvidenceLookup) -> Vec<String> {
    const OF_TARGETS: [&str; 13] =
        ["access", "resource", "change", "metric", "forecast", "log", "health", "incident", "approval", "alert", "audit", "finding", "vulnerability"];
    const OF_ACTORS: [&str; 5] = ["agent", "alert", "audit", "change", "deliberation"];
    // `open` and `closed` are told apart, or every state has its own complete count.
    const OF_STATES: [&str; 7] = ["resource", "alert", "incident", "finding", "approval", "agent", "deliberation"];
    let source = lookup.source.as_str();
    let mut out = Vec::new();
    // A relation takes the type as its other end, and a cost says itself that no group is stored.
    // Rates of a log table belong to its workspace, and events of a service to a region.
    if source == "cost" {
        // Says itself what it holds of a group. The subscription is applied.
    } else if !OF_TARGETS.contains(&source) && source != "relation" {
        out.extend(target_filter_text(lookup));
    }
    if !lookup.actor.is_empty() && !OF_ACTORS.contains(&source) {
        out.push(lookup.actor.clone());
    }
    // Only open vulnerabilities are kept.
    let open_ones = source == vulnerabilities::SOURCE && lookup.states.iter().all(|s| s == "open");
    if !lookup.states.is_empty() && !OF_STATES.contains(&source) && !open_ones {
        out.push(format!("state {}", lookup.states.join(", ")));
    }
    if matches!(source, "resource" | "agent" | "job" | vulnerabilities::SOURCE) && lookup.actor.is_empty() && !matches!(period(lookup), (None, None)) {
        out.push(format!("{}: they are the ones that exist now", period_text(lookup)));
    }
    out
}

/// Where Core stores the actions of its version.
const ACTION_LIST_KEY: &str = "operator-projection:workflow:workflow.action-type-list";

/// When Core last wrote the actions, or nothing when that cannot be read.
async fn action_list_version(db: &DbHandle) -> Option<String> {
    let sql = format!("SELECT updated_at FROM state_kv WHERE key = {}", pg_quote_literal(ACTION_LIST_KEY));
    let found = db.query_single_readonly(&sql).await.ok()?;
    Some(found.rows.first().map(|row| cell_str(row, 0)).unwrap_or_default())
}

/// The complete lists a plan may choose from. They change slowly, so one minute of reuse is enough.
/// An update brings new actions at once, so a list from before it is not used again.
pub async fn evidence_plan_catalog(db: &DbHandle) -> Option<EvidencePlanCatalog> {
    use std::sync::OnceLock;
    use tokio::sync::Mutex;
    static CACHE: OnceLock<Mutex<Option<(std::time::Instant, Option<String>, EvidencePlanCatalog)>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(|| Mutex::new(None)).lock().await;
    let version = action_list_version(db).await;
    if let Some((at, of, catalog)) = cache.as_ref() {
        if at.elapsed() < std::time::Duration::from_secs(60) && (version.is_none() || *of == version) {
            return Some(EvidencePlanCatalog { now_kst: now_kst(), ..catalog.clone() });
        }
    }
    let results = db
        .query_many_readonly(&[
            "SELECT DISTINCT properties->>'type' FROM ontology_resource \
             WHERE object_type = 'Resource' AND COALESCE(properties->>'type', '') <> '' ORDER BY 1",
            "SELECT DISTINCT split_part(id, '/', 3) FROM ontology_resource \
             WHERE object_type = 'Resource' AND split_part(id, '/', 2) = 'resource-group' ORDER BY 1",
            "SELECT DISTINCT metric_or_change_concept || ' (' || resource_type || ')' \
             FROM azure_telemetry_rollup_hourly WHERE resource_type NOT LIKE 'microsoft.%' \
             AND resource_type NOT IN ('arm.resourcechange', 'finops.cost', 'observability.resource-health') \
             AND metric_or_change_concept NOT LIKE 'activity\\_%' \
             AND metric_or_change_concept NOT LIKE 'domain\\_%' ORDER BY 1",
            // The list that the agents work with. The nodes of the ontology come from the same files.
            "SELECT action->>'name' FROM state_kv, jsonb_array_elements(value->'action_types') action \
             WHERE key = 'operator-projection:workflow:workflow.action-type-list' \
               AND split_part(action->>'name', '.', 1) IN ('ops', 'remediate') ORDER BY 1",
            alerts::KINDS_SQL,
            "SELECT DISTINCT lower(subject_type) FROM inventory_observation_journal \
             WHERE source_identity = 'fdai.delivery.azure_log_observer'",
        ])
        .await
        .ok()?;
    let names = crate::repos::overview::fetch_subscription_names(db).await;
    let column = |i: usize| -> Vec<String> {
        results
            .get(i)
            .map(|r| r.rows.iter().map(|row| cell_str(row, 0)).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default()
    };
    let (resource_types, changed) = (column(0), column(5));
    let catalog = EvidencePlanCatalog {
        now_kst: String::new(),
        past_resource_types: ARM_TYPES
            .iter()
            .filter(|(arm, kind)| changed.iter().any(|c| c == arm) && !resource_types.iter().any(|t| t == kind))
            .map(|(_, kind)| kind.to_string())
            .collect(),
        resource_types,
        resource_groups: column(1),
        subscriptions: subscriptions_of(&names["subscriptions"]),
        metrics: column(2),
        // The catalog also names changes that nobody can carry out. Offering one would end in a refusal.
        action_types: column(3)
            .into_iter()
            .filter(|action| fdai_agents::change::EXECUTABLE_ACTIONS.contains(&action.as_str()))
            .collect(),
        alert_kinds: column(4).iter().map(|kind| alerts::labelled_kind(kind)).collect(),
        vulnerabilities: fdai_agents::waf_rules::mitigations()
            .iter()
            .map(|known| format!("{} ({}; {})", known.cve, known.title, known.affects))
            .collect(),
    };
    *cache = Some((std::time::Instant::now(), version, catalog.clone()));
    Some(EvidencePlanCatalog { now_kst: now_kst(), ..catalog })
}

/// The observed subscriptions. A name that two of them have gets the begin of the id, so that each can be meant.
pub(crate) fn subscriptions_of(rows: &Value) -> Vec<PlanSubscription> {
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").trim().to_string();
    let rows: Vec<&Value> = rows.as_array().into_iter().flatten().filter(|row| !crate::repos::overview::is_unattributed_subscription_key(&text(row, "scope"))).collect();
    let short = |row: &Value| {
        let id = text(row, "id");
        id.get(..8).map_or_else(|| text(row, "scope"), String::from)
    };
    rows.iter()
        .map(|row| {
            let name = text(row, "name");
            let twice = rows.iter().filter(|other| text(other, "name").eq_ignore_ascii_case(&name)).count() > 1;
            let name = if name.is_empty() { short(row) } else if twice { format!("{name} ({})", short(row)) } else { name };
            PlanSubscription { name, scope: text(row, "scope"), id: text(row, "id") }
        })
        .filter(|one| !one.scope.is_empty())
        .collect()
}

/// Where a name of a question lies: a resource, or with an empty `name` a resource group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NamedPlace {
    pub(crate) name: String,
    pub(crate) scope: String,
    pub(crate) group: String,
}

/// Where the resources with these names and the groups lie.
pub(crate) async fn places_of_names(db: &DbHandle, names: &[String], groups: &[String]) -> Vec<NamedPlace> {
    let lower = |items: &[String]| items.iter().map(|item| item.to_lowercase()).collect::<Vec<_>>();
    let (names, groups) = (lower(names), lower(groups));
    // An empty list is no valid condition, and one failed query would lose the answer of the other.
    let named = if names.is_empty() { String::from("false") } else { estate::name_match_sql(&names) };
    let grouped = if groups.is_empty() { String::from("false") } else { format!("lower(split_part(r.id, '/', 3)) IN ({})", sql_list(&groups)) };
    // fdai-ignore: fdai-ql/rust-sqli-format reason=values are quoted literals
    let of_names = format!(
        "SELECT DISTINCT lower(COALESCE(r.properties->>'name', '')), lower(r.id) FROM ontology_resource r WHERE r.object_type = 'Resource' AND {named} LIMIT 200"
    );
    // fdai-ignore: fdai-ql/rust-sqli-format reason=values are quoted literals
    let of_groups = format!(
        "SELECT DISTINCT '', lower(split_part(r.id, '/', 1) || '/resource-group/' || split_part(r.id, '/', 3)) FROM ontology_resource r \
         WHERE r.object_type = 'Resource' AND split_part(r.id, '/', 2) = 'resource-group' AND {grouped} LIMIT 200"
    );
    let Ok(read) = db.query_many_readonly(&[&of_names, &of_groups]).await else { return Vec::new() };
    let mut out = Vec::new();
    for (of_name, rows) in [(true, &read[0].rows), (false, &read[1].rows)] {
        for row in rows {
            let id = cell_str(row, 1);
            let mut parts = id.split('/');
            let (scope, group) = (parts.next().unwrap_or("").to_string(), parts.nth(1).unwrap_or("").to_string());
            let last = id.rsplit('/').next().unwrap_or("");
            if of_name {
                // The question may write the name, the end of the path or the whole path.
                out.extend(names.iter().filter(|name| [cell_str(row, 0).as_str(), last, id.as_str()].contains(&name.as_str())).map(|name| NamedPlace { name: name.clone(), scope: scope.clone(), group: group.clone() }));
            } else {
                out.push(NamedPlace { name: String::new(), scope, group });
            }
        }
    }
    out
}

/// Today and yesterday in Korean time, for the text that an answer is written from.
#[must_use]
pub fn today_and_yesterday() -> (String, String) {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
        .saturating_add(9 * 3600)
        .div_euclid(86_400);
    let day = |days: i64| {
        let (y, m, d) = civil_date(days);
        format!("{y:04}-{m:02}-{d:02}")
    };
    (day(days), day(days - 1))
}

fn now_kst() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let days_from = (seconds + 9 * 3600).div_euclid(86_400);
    let weekday = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"]
        [usize::try_from(days_from.rem_euclid(7)).unwrap_or(0)];
    let second_of_day = (seconds + 9 * 3600).rem_euclid(86_400);
    let (y, m, d) = civil_date(days_from);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} {weekday}",
        second_of_day / 3600,
        second_of_day % 3600 / 60
    )
}

/// Year, month and day of a count of days since 1970-01-01.
pub(crate) fn civil_date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, doy - (153 * mp + 2) / 5 + 1)
}

/// Run every lookup of the plan at the same time. `product`, `me`, `note`, `setting` and `mitigation` are answered
/// by the caller, which knows the product guide and the signed-in person and prepares the orders.
pub async fn run_evidence_lookups(db: &DbHandle, lookups: &[EvidenceLookup]) -> Vec<LookupResult> {
    let records = futures_util::future::join_all(lookups.iter().map(|lookup| run_one(db, lookup)));
    let (named, records) = tokio::join!(estate::gone_or_stopped(db, lookups), records);
    // Whether the named resource still exists and runs changes how every other record is read.
    named.into_iter().chain(records.into_iter().flatten()).collect()
}

/// Sources that hold events. Their newest record can be hours old although they were counted just now.
const OF_EVENTS: [&str; 9] = ["alert", "change", "log", "incident", "approval", "audit", "finding", "deliberation", "agent"];

async fn run_one(db: &DbHandle, lookup: &EvidenceLookup) -> Option<LookupResult> {
    let mut result = match lookup.source.as_str() {
        "resource" => estate::resources(db, lookup).await,
        access::SOURCE => access::access(db, lookup).await,
        "relation" => graph::relations(db, lookup).await,
        "change" => history::changes(db, lookup).await,
        "metric" => history::metrics(db, lookup, false).await,
        "forecast" => history::metrics(db, lookup, true).await,
        "log" => history::logs(db, lookup).await,
        "health" => history::health(db, lookup).await,
        "incident" => operations::incidents(db, lookup).await,
        "approval" => operations::approvals(db, lookup).await,
        "alert" => alerts::alerts(db, lookup).await,
        "audit" => operations::audit(db, lookup).await,
        "deliberation" => operations::deliberations(db, lookup).await,
        "agent" => match agent_log::agent_of(lookup) {
            Some(agent) => agent_log::records(db, lookup, agent).await,
            None => operations::agents(db, lookup).await,
        },
        "job" => jobs::jobs(db, lookup).await,
        "finding" => governance::findings(db, lookup).await,
        vulnerabilities::SOURCE => vulnerabilities::vulnerabilities(db, lookup).await,
        "cost" => governance::costs(db, lookup).await,
        "document" => governance::documents(db, lookup).await,
        _ => return None,
    };
    if result.total.is_none() && !result.before_records && !result.name_not_found {
        eprintln!("chat evidence: the {} lookup could not be read", lookup.source);
    }
    if !lookup.unmatched.is_empty() {
        let lost = lookup.unmatched.join(", ");
        // The types and groups that a lookup can ask for are those of the collected resources.
        result.lines.insert(0, if lookup.source == "resource" {
            format!("NOT IN THE INVENTORY: no collected resource is of {lost}. The records below are OTHER resources that nobody asked for. Say in plain words what does not exist here, and never speak of a filter.")
        } else {
            format!("UNKNOWN FILTER: {lost} exists in no list of this inventory. The records below are NOT restricted by it. Say so.")
        });
    }
    if result.total.is_some() && OF_EVENTS.contains(&lookup.source.as_str()) {
        result.counted_at = crate::domains::chat::now_utc_iso();
    }
    let unread = unread_filters(lookup);
    if !unread.is_empty() {
        result.lines.insert(0, format!(
            "These records are NOT restricted to {}. The total counts all of them, so it is not the number for that restriction: say that this number is not known.",
            unread.join("; ")
        ));
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tables of all sources, as far as the lookups read them.
    const RECORD_TABLES: &str = "ALTER TABLE ontology_finding ADD details jsonb, ADD resolved_at timestamptz; \
         CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
         CREATE TABLE audit_log (seq bigint, event_id uuid, correlation_id text, actor text, action_kind text, mode text, \
           entry jsonb DEFAULT '{}', created_at timestamptz DEFAULT now()); \
         CREATE TABLE operator_incident_projection (correlation_id text, valid_from_seq bigint, valid_to_seq bigint, \
           last_seq bigint, projected_state text, projected_vertical text, projected_severity text, search_document text, \
           group_history_count bigint, has_incident_activity boolean, history jsonb, has_canonical_incident boolean, \
           canonical_incident_id text, canonical_incident_number text, canonical_ticket_id text, canonical_opened_at text); \
         CREATE TABLE inventory_observation_journal (watermark bigint, observation_id text, subject_kind text, \
           observation_kind text, mutation_kind text, subject_ref text, subject_type text, properties jsonb, \
           property_mask text[], operation text, operation_status text, source_identity text, source_event_id text, \
           effective_at timestamptz, observed_at timestamptz, recorded_at timestamptz, provider_event_at timestamptz, \
           from_id text, link_type text, to_id text, tombstone_confirmed boolean, scope_ref text, provider_ref text); \
         CREATE TABLE agent_deliberation_session (id text, category text, trigger_kind text, status text, \
           consensus_state text, title_ko text, title_en text, summary_ko text, summary_en text, scope_ref text, \
           moderator_agent text, participants jsonb, round_count integer, created_at timestamptz, completed_at timestamptz); \
         CREATE TABLE agent_deliberation_turn (session_id text, turn_index integer, round_no integer, speaker_agent text, \
           turn_kind text, body_ko text, body_en text, created_at timestamptz); \
         CREATE TABLE agent_event (seq bigint, topic text, publisher text, correlation_id text, payload jsonb, emitted_at timestamptz); \
         CREATE TABLE agent_event_delivery (agent text, seq bigint, state text); \
         CREATE TABLE agent_state (agent text, key text, value jsonb, updated_at timestamptz); \
         CREATE TABLE agent_runtime (agent text, last_seen_at timestamptz, last_error text, last_error_at timestamptz); \
         CREATE TABLE azure_telemetry_series (resource_id text, resource_type text, metric_or_change_concept text, \
           valid_at timestamptz, value double precision, status_tag text); \
         CREATE TABLE azure_telemetry_rollup_hourly (resource_id text, metric_or_change_concept text, bucket_hour timestamptz)";

    #[test]
    fn a_calendar_period_is_korean_time_and_includes_its_last_day() {
        let lookup = EvidenceLookup {
            since: String::from("2026-12-20"),
            until: String::from("2026-12-22"),
            ..EvidenceLookup::default()
        };
        assert_eq!(
            period_sql(&lookup, "t"),
            " AND t >= '2026-12-20 +09'::timestamptz AND t < ('2026-12-22 +09'::timestamptz + interval '1 day')"
        );
        assert_eq!(period_sql(&EvidenceLookup::default(), "t"), "");
    }

    #[test]
    fn a_result_never_presents_a_part_as_the_whole() {
        let mut result = LookupResult::new(&EvidenceLookup::default(), "x");
        result.total = Some(5);
        result.listed = 2;
        assert!(result.evidence(7_000).contains("NOT listed=3"));
        result.skipped = 2;
        assert!(result.evidence(7_000).contains("already shown in earlier answers=2, listed below=2, still NOT listed=1"));
        result.skipped = 0;
        result.listed = 5;
        assert!(result.evidence(7_000).contains("total=5 (complete)"));
        result.lines = (0..400).map(|i| format!("- line {i} with some more words in it")).collect();
        assert!(result.evidence(7_000).contains("further entries are left out here"));
        assert!(result.clone().failed().evidence(7_000).contains("total=unknown"));
    }

    #[test]
    fn the_time_of_a_count_is_not_the_time_of_the_newest_event() {
        let mut result = LookupResult { observed_at: String::from("2026-12-01T03:00:00Z"), ..LookupResult::default() };
        let kst = |at: &str| format_iso_utc_to_kst(at);
        assert!(result.evidence(7_000).contains(&format!("| observed {}", kst("2026-12-01T03:00:00Z"))));
        assert_eq!(result.as_of(), "2026-12-01T03:00:00Z");
        result.counted_at = String::from("2026-12-01T05:00:00Z");
        let text = result.evidence(7_000);
        assert!(text.contains(&format!("| counted at {} | newest record from {}", kst("2026-12-01T05:00:00Z"), kst("2026-12-01T03:00:00Z"))), "{text}");
        assert_eq!(result.as_of(), "2026-12-01T05:00:00Z");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_time_without_any_record_is_unknown_for_every_source() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_record_start", &["vm-a compute.vm"], &[]).await;
        graph
            .run(
                RECORD_TABLES,
            )
            .await;
        let db = graph.db.clone();
        for (source, actor) in [("audit", ""), ("audit", "Thor"), ("change", ""), ("incident", ""), ("approval", ""),
            ("finding", ""), ("deliberation", ""), ("log", ""), ("agent", "Thor"), ("alert", "")] {
            let month = EvidenceLookup {
                source: source.to_string(),
                actor: actor.to_string(),
                since: String::from("2000-01-01"),
                until: String::from("2000-01-31"),
                ..EvidenceLookup::default()
            };
            let read = run_evidence_lookups(&db, &[month]).await;
            assert!(read[0].before_records && read[0].total.is_none(), "{source} {actor}: {:?}", read[0]);
            assert!(read[0].lines.iter().any(|l| l.contains("UNKNOWN")), "{source} {actor}: {:?}", read[0].lines);
        }
        drop(db);
        graph.remove().await;
    }

    /// People call a change by a name that no record has. The requests are listed then, and it is said.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_request_is_found_when_the_question_names_it_in_other_words() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_request_names", &[], &[]).await;
        graph.run(RECORD_TABLES).await;
        graph
            .run(
                "INSERT INTO state_kv (key, value) SELECT 'hil_park:' || n, jsonb_build_object('status', 'approved', 'approval_id', 'a-' || n, \
                   'action_type', 'ops.deploy-waf-gateway', 'submitter_oid', 'person-1', 'approval_context', jsonb_build_object('origin', 'incident-action-launchpad'), \
                   'action', jsonb_build_object('target_resource_ref', 'scope-1/resource-group/rg-1/providers/microsoft.network/virtualnetworks/net-' || n)) \
                   FROM generate_series(1, 2) n",
            )
            .await;
        let db = graph.db.clone();
        let ask = |name: &str| EvidenceLookup { source: String::from("approval"), names: vec![name.to_string()], ..EvidenceLookup::default() };
        let read = run_evidence_lookups(&db, &[ask("shield-of-the-shop"), ask("net-1")]).await;
        drop(db);
        graph.remove().await;
        let (other, exact) = (read[0].lines.join("\n"), read[1].lines.join("\n"));
        assert!(other.contains("No request has the name shield-of-the-shop") && other.contains("net-1") && other.contains("net-2"), "{other}");
        assert!(!exact.contains("No request has the name") && exact.contains("  - asked") && !exact.contains("net-2"), "{exact}");
    }

    /// After an update the chat must not deny an action that Core has just brought.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_new_action_can_be_asked_for_as_soon_as_core_has_written_it() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_new_action", &[], &[]).await;
        graph.run(RECORD_TABLES).await;
        graph.run("ALTER TABLE azure_telemetry_rollup_hourly ADD resource_type text").await;
        let write = |actions: &str| {
            format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ('{ACTION_LIST_KEY}', '{{\"action_types\": [{actions}]}}', NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
            )
        };
        let db = graph.db.clone();
        graph.run(&write(r#"{"name": "remediate.tag-add"}"#)).await;
        let before = evidence_plan_catalog(&db).await.expect("catalog").action_types;
        graph.run(&write(r#"{"name": "remediate.tag-add"}, {"name": "remediate.set-tls-policy"}"#)).await;
        let after = evidence_plan_catalog(&db).await.expect("catalog").action_types;
        drop(db);
        graph.remove().await;
        assert_eq!(before, ["remediate.tag-add"]);
        assert_eq!(after, ["remediate.set-tls-policy", "remediate.tag-add"]);
    }

    /// Without the place of a name, a question about one resource also gets those of the same name elsewhere.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_name_or_a_group_alone_is_found_where_it_lies() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_places", &[], &[]).await;
        graph
            .run(
                "INSERT INTO ontology_resource (id, object_type, properties) SELECT 'scope-' || n || '/resource-group/rg-' || n || '/providers/microsoft.compute/virtualmachines/vm-a', \
                   'Resource', '{\"type\": \"compute.vm\", \"name\": \"vm-a\"}' FROM generate_series(1, 2) n",
            )
            .await;
        let db = graph.db.clone();
        let list = |items: &[&str]| items.iter().map(ToString::to_string).collect::<Vec<_>>();
        let by_name = places_of_names(&db, &list(&["VM-a"]), &[]).await;
        let by_group = places_of_names(&db, &[], &list(&["rg-2"])).await;
        let none = places_of_names(&db, &[], &[]).await;
        drop(db);
        graph.remove().await;
        let of = |found: &[NamedPlace]| { let mut out: Vec<_> = found.iter().map(|p| format!("{} {} {}", p.name, p.scope, p.group)).collect(); out.sort(); out };
        assert_eq!(of(&by_name), ["vm-a scope-1 rg-1", "vm-a scope-2 rg-2"]);
        assert_eq!(of(&by_group), [" scope-2 rg-2"]);
        assert!(none.is_empty());
    }

    /// Two versions of the collector wrote the same act, which happened once.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_act_that_stands_twice_counts_once() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_acts_once", &[], &[]).await;
        graph.run(RECORD_TABLES).await;
        graph
            .run(
                "INSERT INTO inventory_observation_journal (watermark, source_identity, subject_kind, operation, operation_status, subject_ref, effective_at, properties) \
                 SELECT row_number() OVER (), 'fdai.delivery.azure_log_observer', 'object', op, status, 'scope-1/resource-group/rg/providers/microsoft.app/containerapps/web', \
                   now() - make_interval(hours => h), jsonb_build_object('caller', '[REDACTED:EMAIL]', 'event_timestamp', 'at-' || h) \
                 FROM (VALUES ('Microsoft.App/containerApps/stop/action', 'Succeeded', 1), ('microsoft.app/containerapps/stop/action', 'Succeeded', 1), \
                   ('Microsoft.App/containerApps/stop/action', 'Succeeded', 2), ('Microsoft.App/containerApps/start/action', 'Failed', 3), \
                   ('Microsoft.App/containerApps/start/action', 'Failed', 3)) v(op, status, h)",
            )
            .await;
        let db = graph.db.clone();
        let ask = |source: &str| EvidenceLookup { source: source.to_string(), names: vec![String::from("web")], last_minutes: 24 * 60, ..EvidenceLookup::default() };
        let read = run_evidence_lookups(&db, &[ask("change"), ask("log")]).await;
        drop(db);
        graph.remove().await;
        let of = |source: &str| read.iter().find(|r| r.source == source).unwrap_or_else(|| panic!("no {source}"));
        assert_eq!((of("change").total, of("log").total), (Some(3), Some(1)), "{read:#?}");
        let unnamed = &of("change").unnamed;
        assert_eq!((unnamed.total, unnamed.listed.len()), (3, 2), "{unnamed:#?}");
        let stop = unnamed.listed.iter().find(|a| a.operation.contains("stop")).unwrap_or_else(|| panic!("no stop"));
        assert_eq!((stop.times, stop.at.clone()), (2, vec![String::from("at-1"), String::from("at-2")]));
        assert!(of("change").lines.contains(&stop.line));
    }

    /// Many deletions hid who created something, and their number was given as deleted resource groups.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn deletions_hide_no_creation_and_deleted_groups_are_counted_by_name() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_acts_kinds", &[], &[]).await;
        graph.run(RECORD_TABLES).await;
        graph
            .run(
                "INSERT INTO inventory_observation_journal (watermark, source_identity, subject_kind, operation, operation_status, subject_ref, effective_at, properties) \
                 SELECT row_number() OVER (), 'fdai.delivery.azure_log_observer', 'object', op, status, 'scope-1/resource-group/' || target, \
                   now() - make_interval(mins => m), jsonb_build_object('caller', caller, 'event_timestamp', 'at-' || m) FROM ( \
                   SELECT 'Microsoft.Network/publicIPAddresses/delete' AS op, 'Succeeded' AS status, 'rg/providers/x/y/ip-' || n AS target, n AS m, '[REDACTED:EMAIL]' AS caller FROM generate_series(1, 60) n \
                   UNION ALL SELECT 'Microsoft.Authorization/roleAssignments/write', 'Succeeded', 'rg/providers/x/y/role-' || n, 100 + n, '[REDACTED:EMAIL]' FROM generate_series(1, 3) n \
                   UNION ALL SELECT 'Microsoft.Resources/subscriptions/resourcegroups/delete', 'Succeeded', target, 200 + m, 'app-1' FROM (VALUES ('RG-a', 1), ('rg-a', 2), ('rg-b', 3)) v(target, m) \
                   UNION ALL SELECT 'Microsoft.Resources/subscriptions/resourcegroups/delete', 'Failed', 'rg-c', 300, 'app-1') v",
            )
            .await;
        let db = graph.db.clone();
        let read = run_evidence_lookups(&db, &[EvidenceLookup { source: String::from("change"), last_minutes: 24 * 60, ..EvidenceLookup::default() }]).await;
        drop(db);
        graph.remove().await;
        let (text, listed) = (read[0].lines.join("\n"), &read[0].unnamed.listed);
        assert!(text.contains("Deleted resource groups: 2 different groups (complete), newest first: rg-a, rg-b."), "{text}");
        assert!(text.contains("63 operations on 63 resources (3 created or updated, 60 deleted, 0 other actions, 0 without success)"), "{text}");
        assert!(text.contains("app-1 4 operations on 4 resources (0 created or updated, 3 deleted, 0 other actions, 1 without success)"), "{text}");
        assert_eq!(listed.iter().filter(|act| act.operation.contains("roleAssignments")).count(), 3, "{text}");
        let times: Vec<&str> = read[0].lines.iter().filter(|l| l.starts_with("  - ")).map(|l| &l[4..27]).collect();
        assert!(times.len() == 40 && times.windows(2).all(|w| w[0] >= w[1]), "{times:?}");
    }

    /// A count of one kind of resource has to cover every record, not only the listed ones, whatever the
    /// record calls its target: the id of Azure or the id of the inventory.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn every_source_counts_all_records_of_one_type() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_type_counts", &[], &[]).await;
        graph.run(RECORD_TABLES).await;
        // One address, one network with a part, and 60 machines: records of the machines fill every list.
        graph
            .run(
                "CREATE TABLE seed AS SELECT n, 'scope-1/resource-group/rg-' || (n % 2) || '/providers/microsoft.' || kind AS id, type \
                   FROM (SELECT n, 'compute/virtualmachines/vm-' || n AS kind, 'compute.vm' AS type FROM generate_series(1, 60) n \
                         UNION ALL VALUES (61, 'network/publicipaddresses/ip-1', 'network.public-ip'), \
                           (62, 'network/virtualnetworks/net-1', 'network.vnet'), \
                           (63, 'network/virtualnetworks/net-1/subnets/s-1', 'network.subnet')) k; \
                 CREATE TABLE hit AS SELECT s.*, m, s.n * 100 + m AS k, now() - make_interval(mins => CASE WHEN s.n > 60 THEN 600 + m ELSE s.n END) AS at \
                   FROM seed s, generate_series(1, 50) m WHERE m <= CASE WHEN s.n = 61 THEN 45 WHEN s.n > 61 THEN 3 ELSE 1 END; \
                 INSERT INTO ontology_resource (id, object_type, properties) SELECT id, 'Resource', jsonb_build_object('type', type, \
                   'name', regexp_replace(id, '^.*/', ''), 'properties', jsonb_build_object('publicNetworkAccess', CASE WHEN n % 3 = 0 THEN 'Enabled' ELSE 'Disabled' END)) FROM seed; \
                 INSERT INTO state_kv (key, value) SELECT 'runtime:operational-alert:' || k, jsonb_build_object('id', 'ALT-' || k, 'category', 'x', \
                   'severity', 'high', 'state', 'open', 'detected_at', to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), 'observation', '', \
                   'resource', replace(replace(id, 'scope-1/resource-group', '/subscriptions/s/resourceGroups'), 'publicipaddresses', 'publicIPAddresses')) FROM hit; \
                 INSERT INTO state_kv (key, value) SELECT 'hil_park:' || k, jsonb_build_object('status', CASE WHEN m % 2 = 0 THEN 'cancelled' ELSE 'expired' END, \
                   'action', jsonb_build_object('target_resource_ref', id)) FROM hit; \
                 INSERT INTO audit_log (seq, actor, action_kind, mode, entry, created_at) SELECT k, 'Var', 'hil.requested', 'shadow', jsonb_build_object('target_resource_ref', id), at FROM hit; \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) SELECT 'azure-policy.' || m, id, 'medium', 'open', at, \
                   jsonb_build_object('cve_ids', CASE WHEN n = 61 AND m < 4 THEN jsonb_build_array('CVE-2026-' || (m % 2)) ELSE '[]' END) FROM hit; \
                 INSERT INTO inventory_observation_journal (source_identity, subject_kind, operation, operation_status, subject_ref, effective_at, properties) \
                   SELECT 'fdai.delivery.azure_log_observer', 'object', CASE WHEN m % 3 = 0 THEN 'microsoft.x/y/delete' WHEN m = 4 THEN 'Microsoft.X/Y/write' ELSE 'microsoft.x/y/write' END, CASE WHEN m = 1 THEN 'Failed' ELSE 'Succeeded' END, \
                   id || CASE WHEN m = 2 THEN '/parts/' || m WHEN m = 3 THEN '/providers/microsoft.insights/diagnosticsettings/d' ELSE '' END, at, jsonb_build_object('caller', 'c-' || m) FROM hit; \
                 INSERT INTO operator_incident_projection (correlation_id, canonical_incident_id, canonical_incident_number, projected_state, projected_severity, \
                   has_canonical_incident, canonical_opened_at, history, search_document) \
                   SELECT 'c-' || k, 'i-' || k, 'INC-' || k, 'open', 'high', true, to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   jsonb_build_array(jsonb_build_object('entry', jsonb_build_object('target_ref', id, 'incident_class', 'service'))), id FROM hit",
            )
            .await;
        let db = graph.db.clone();
        let ask = |source: &str, types: &[&str], without: &[&str], groups: &[&str]| EvidenceLookup {
            source: source.to_string(),
            types: types.iter().map(ToString::to_string).collect(),
            excluded_types: without.iter().map(ToString::to_string).collect(),
            resource_groups: groups.iter().map(ToString::to_string).collect(),
            last_minutes: 24 * 60,
            ..EvidenceLookup::default()
        };
        let mut wrong = Vec::new();
        // The parts of a network are its own in every record, but a finding names exactly one resource.
        for (source, of_the_net) in [("alert", 6), ("audit", 6), ("change", 6), ("incident", 6), ("finding", 3)] {
            let read = run_evidence_lookups(&db, &[
                ask(source, &["network.public-ip"], &[], &[]),
                ask(source, &["network.vnet"], &[], &[]),
                ask(source, &[], &["compute.vm"], &[]),
                ask(source, &["compute.vm"], &[], &["rg-1"]),
                ask(source, &[], &[], &[]),
            ])
            .await;
            let totals: Vec<_> = read.iter().map(|r| r.total.unwrap_or(-1)).collect();
            if totals != [45, of_the_net, 51, 30, 111] || read[0].lines.iter().any(|l| l.contains("NOT restricted")) {
                wrong.push(format!("{source}: {totals:?} {:?}", read[0].lines.first()));
            }
        }
        let read = run_evidence_lookups(&db, &[
            ask("approval", &["network.public-ip"], &[], &[]),
            ask("change", &["network.public-ip"], &[], &[]),
            ask("log", &["network.public-ip"], &[], &[]),
            ask("finding", &["network.public-ip"], &[], &[]),
            EvidenceLookup { settings: vec![String::from("publicNetworkAccess")], last_minutes: 0, ..ask("resource", &["compute.vm"], &[], &[]) },
            ask("deliberation", &["network.public-ip"], &[], &[]),
        ])
        .await;
        // The network parts move to a second subscription. What the two hold has to come to the whole.
        graph
            .run(
                "UPDATE ontology_resource SET id = replace(id, 'scope-1/', 'scope-2/') WHERE id LIKE '%/microsoft.network/%'; \
                 UPDATE ontology_finding SET resource_ref = replace(resource_ref, 'scope-1/', 'scope-2/') WHERE resource_ref LIKE '%/microsoft.network/%'; \
                 UPDATE inventory_observation_journal SET subject_ref = replace(subject_ref, 'scope-1/', 'scope-2/') WHERE subject_ref LIKE '%/microsoft.network/%'; \
                 UPDATE audit_log SET entry = replace(entry::text, 'scope-1/', 'scope-2/')::jsonb WHERE entry::text LIKE '%/microsoft.network/%'; \
                 UPDATE operator_incident_projection SET history = replace(history::text, 'scope-1/', 'scope-2/')::jsonb WHERE history::text LIKE '%/microsoft.network/%'; \
                 UPDATE state_kv SET value = replace(replace(value::text, 'scope-1/', 'scope-2/'), '/subscriptions/s/', '/subscriptions/t/')::jsonb WHERE value::text LIKE '%/microsoft.network/%'",
            )
            .await;
        for source in ["resource", "alert", "audit", "change", "incident", "finding"] {
            let of = |scope: &str, id: &str| EvidenceLookup {
                subscriptions: vec![PlanSubscription { name: format!("shop {scope}"), scope: scope.into(), id: id.into() }],
                last_minutes: if source == "resource" { 0 } else { 24 * 60 },
                ..ask(source, &[], &[], &[])
            };
            let read = run_evidence_lookups(&db, &[of("scope-1", "s"), of("scope-2", "t"), of("scope-3", "u")]).await;
            let totals: Vec<_> = read.iter().map(|r| r.total.unwrap_or(-1)).collect();
            // A subnet is a part of its network and no resource of its own.
            if totals != [60, if source == "resource" { 2 } else { 51 }, 0] {
                wrong.push(format!("{source} by subscription: {totals:?} {:?}", read[1].lines.first()));
            }
        }
        drop(db);
        graph.remove().await;
        assert!(wrong.is_empty(), "{wrong:#?}");
        let has = |i: usize, text: &str| assert!(read[i].lines.iter().any(|l| l.contains(text)), "{text}: {:#?}", read[i].lines);
        has(0, "no longer wait: 45 (complete count by outcome: expired 23, cancelled 22). The newest 20");
        has(1, "Count by operation and result (complete): microsoft.x/y/write Succeeded 29 times on 2 resources; microsoft.x/y/delete Succeeded 15 times on 2 resources");
        has(1, "what was done and its result: creations or updates Succeeded 29 times on 2 resources; creations or updates Failed 1 times on 1 resources; deletions Succeeded 15");
        assert_eq!(read[2].total, Some(1));
        has(3, "3 findings on 1 resources. With a CVE number: 3 findings, 2 different CVE numbers");
        has(3, "The 40 rules below hold 40 of the findings. 5 findings");
        has(4, "Complete count by publicNetworkAccess, over all 60 resources and not only the listed ones: Disabled 40; Enabled 20");
        has(5, "NOT restricted to resources of type network.public-ip");
    }

    #[test]
    fn a_type_without_any_resource_left_still_restricts_the_records() {
        let lookup = EvidenceLookup { excluded_types: vec![String::from("kubernetes-cluster")], ..EvidenceLookup::default() };
        let sql = type_condition(&lookup, "x", true);
        assert!(sql.starts_with(" AND NOT (") && sql.contains("ARRAY['microsoft.containerservice/managedclusters']"), "{sql}");
    }

    #[test]
    fn a_filter_that_a_source_cannot_apply_is_told() {
        let lookup = |source: &str| EvidenceLookup {
            source: source.to_string(),
            actor: String::from("a-person"),
            types: vec![String::from("compute.vm")],
            states: vec![String::from("failed")],
            last_minutes: 60,
            ..EvidenceLookup::default()
        };
        assert_eq!(unread_filters(&lookup("alert")), Vec::<String>::new());
        assert_eq!(unread_filters(&lookup("finding")), ["a-person"]);
        assert_eq!(unread_filters(&lookup("change")), ["state failed"]);
        assert_eq!(unread_filters(&lookup("deliberation")), ["resources of type compute.vm"]);
        assert!(unread_filters(&EvidenceLookup { actor: String::new(), ..lookup("resource") })[0].contains("exist now"));
    }

    #[test]
    fn a_period_before_the_first_record_is_unknown_and_no_failure() {
        let result = LookupResult { before_records: true, ..LookupResult::new(&EvidenceLookup::default(), "x") };
        assert!(result.evidence(7_000).contains("total=unknown (nothing was recorded yet"));
    }

    #[test]
    fn a_name_is_matched_as_a_whole_and_its_signs_are_no_pattern() {
        let sql = whole_names_sql("t", &[String::from("vm.a'")]);
        assert!(sql.contains(r"~* '(^|[^[:alnum:]_-])vm\.a\''($|[^[:alnum:]_-])'"), "{sql}");
    }

    #[test]
    fn a_short_target_keeps_the_resource_group() {
        assert_eq!(short_target("scope-1/resource-group/rg-a/providers/x/y/vm-1"), "vm-1 (rg-a)");
        assert_eq!(short_target("scope-1/resource-group/rg-a"), "rg-a");
        assert_eq!(short_target("INC-1"), "INC-1");
    }

    #[test]
    fn dates_come_from_the_day_count() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(20_813), (2026, 12, 26));
        assert_eq!(civil_date(19_782), (2024, 2, 29));
    }
}
