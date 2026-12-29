//! Runs the lookups of an `EvidencePlan` as fixed read-only statements.
//!
//! The plan says which source, which names and which period. Every statement is written here, and a
//! value from the plan reaches it only as a quoted literal. A result always says how many records
//! match in total and how many of them it lists, so an answer never presents a part as the whole.

mod agent_log;
mod alerts;
mod estate;
mod governance;
mod graph;
mod history;
mod notes;
mod operations;
mod properties;
pub mod waf;

pub use agent_log::{agent_named, AGENT_DUTIES};
pub use history::log_line_period;

use super::*;
pub use notes::operating_notes;
use fdai_domain_core::ag_ui_surface::{ChangeBucket, GraphEdgeInput};
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlanCatalog};

/// Rows listed by name: what one answer can show. The total and the complete counts are always given with them.
const LISTED_ROWS: usize = 40;

/// One measured line of a metric, for the chart under the answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LookupSeries {
    pub resource: String,
    pub metric: String,
    /// Start of the time slot (Korean time) and the average in it.
    pub points: Vec<(String, f64)>,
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
    pub listed: usize,
    /// Entries that earlier answers already showed, so they are not listed again.
    pub skipped: i64,
    pub lines: Vec<String>,
    /// Names and identifiers in the lines. An answer may use them.
    pub identifiers: Vec<String>,
    /// Newest observation time (ISO, UTC) of exactly these records.
    pub observed_at: String,
    pub series: Vec<LookupSeries>,
    /// The resources are known, but none of them holds the settings that were asked for.
    pub settings_unheld: bool,
    /// The records themselves name a confirmed cause.
    pub cause_recorded: bool,
    /// Counts per group, largest first, for the bars under the answer.
    pub groups: Vec<(String, i64)>,
    /// Links that were followed, for the relationship drawing.
    pub links: Vec<GraphEdgeInput>,
    pub change_buckets: Vec<ChangeBucket>,
    pub period_ko: String,
    pub period_en: String,
    /// Azure resource ids the names stand for, in the order of the lines.
    pub resource_ids: Vec<String>,
    /// The FDAI agent that wrote these records, when they are the records of one agent.
    pub agent: &'static str,
}

impl LookupResult {
    pub(super) fn new(lookup: &EvidenceLookup, what: impl Into<String>) -> Self {
        Self { source: lookup.source.clone(), what: what.into(), ..Self::default() }
    }

    pub(super) fn identifier(&mut self, raw: &str) {
        let raw = raw.trim();
        if raw.len() >= 2 && !self.identifiers.iter().any(|x| x == raw) {
            self.identifiers.push(raw.to_string());
        }
    }

    pub(super) fn failed(mut self) -> Self {
        self.total = None;
        self.lines = vec![String::from(
            "The read failed. This is not zero: say that this record could not be read now.",
        )];
        self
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
        let observed = if self.observed_at.is_empty() {
            String::new()
        } else {
            format!(" | observed {}", format_iso_utc_to_kst(&self.observed_at))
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
pub(super) fn short_target(id: &str) -> String {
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

/// Lookups that restrict their records to `actor`. The others say that they don't.
const READS_ACTOR: [&str; 5] = ["agent", "alert", "audit", "change", "deliberation"];

/// The complete lists a plan may choose from. They change slowly, so one minute of reuse is enough.
pub async fn evidence_plan_catalog(db: &DbHandle) -> Option<EvidencePlanCatalog> {
    use std::sync::OnceLock;
    use tokio::sync::Mutex;
    static CACHE: OnceLock<Mutex<Option<(std::time::Instant, EvidencePlanCatalog)>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(|| Mutex::new(None)).lock().await;
    if let Some((at, catalog)) = cache.as_ref() {
        if at.elapsed() < std::time::Duration::from_secs(60) {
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
            "SELECT id FROM ontology_resource WHERE object_type = 'ActionType' \
             AND properties->>'category' IN ('ops', 'remediation') ORDER BY 1",
            alerts::KINDS_SQL,
        ])
        .await
        .ok()?;
    let column = |i: usize| -> Vec<String> {
        results
            .get(i)
            .map(|r| r.rows.iter().map(|row| cell_str(row, 0)).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default()
    };
    let catalog = EvidencePlanCatalog {
        now_kst: String::new(),
        resource_types: column(0),
        resource_groups: column(1),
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
    *cache = Some((std::time::Instant::now(), catalog.clone()));
    Some(EvidencePlanCatalog { now_kst: now_kst(), ..catalog })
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
fn civil_date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, doy - (153 * mp + 2) / 5 + 1)
}

/// Run every lookup of the plan at the same time. `product`, `me`, `note` and `mitigation` are answered
/// by the caller, which knows the product guide and the signed-in person and prepares the orders.
pub async fn run_evidence_lookups(db: &DbHandle, lookups: &[EvidenceLookup]) -> Vec<LookupResult> {
    futures_util::future::join_all(lookups.iter().map(|lookup| run_one(db, lookup)))
        .await
        .into_iter()
        .flatten()
        .collect()
}

async fn run_one(db: &DbHandle, lookup: &EvidenceLookup) -> Option<LookupResult> {
    let mut result = match lookup.source.as_str() {
        "resource" => estate::resources(db, lookup).await,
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
        "finding" => governance::findings(db, lookup).await,
        "cost" => governance::costs(db, lookup).await,
        "document" => governance::documents(db, lookup).await,
        _ => return None,
    };
    if result.total.is_none() && !result.before_records {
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
    if !lookup.actor.is_empty() && !READS_ACTOR.contains(&lookup.source.as_str()) {
        result.lines.insert(0, format!("These records are of everyone. They are NOT restricted to {}.", lookup.actor));
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_time_without_any_record_is_unknown_for_every_source() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_record_start", &["vm-a compute.vm"], &[]).await;
        graph
            .run(
                "ALTER TABLE ontology_finding ADD details jsonb, ADD resolved_at timestamptz; \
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
                 CREATE TABLE azure_telemetry_rollup_hourly (resource_id text, metric_or_change_concept text, bucket_hour timestamptz)",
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
