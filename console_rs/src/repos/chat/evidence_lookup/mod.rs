//! Runs the lookups of an `EvidencePlan` as fixed read-only statements.
//!
//! The plan says which source, which names and which period. Every statement is written here, and a
//! value from the plan reaches it only as a quoted literal. A result always says how many records
//! match in total and how many of them it lists, so an answer never presents a part as the whole.

mod estate;
mod governance;
mod graph;
mod history;
mod notes;
mod operations;
mod properties;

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
    pub listed: usize,
    /// Entries that earlier answers already showed, so they are not listed again.
    pub skipped: i64,
    pub lines: Vec<String>,
    /// Names and identifiers in the lines. An answer may use them.
    pub identifiers: Vec<String>,
    /// Newest observation time (ISO, UTC) of exactly these records.
    pub observed_at: String,
    pub series: Vec<LookupSeries>,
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

    /// The block for the answer model, at most `budget` characters long.
    #[must_use]
    pub fn evidence(&self, budget: usize) -> String {
        let count = match self.total {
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
        action_types: column(3),
    };
    *cache = Some((std::time::Instant::now(), catalog.clone()));
    Some(EvidencePlanCatalog { now_kst: now_kst(), ..catalog })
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

/// Run every lookup of the plan at the same time. `product`, `me` and `note` are answered by the caller,
/// which knows the product guide and the signed-in person.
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
        "audit" => operations::audit(db, lookup).await,
        "deliberation" => operations::deliberations(db, lookup).await,
        "agent" => operations::agents(db, lookup).await,
        "finding" => governance::findings(db, lookup).await,
        "cost" => governance::costs(db, lookup).await,
        "document" => governance::documents(db, lookup).await,
        _ => return None,
    };
    if result.total.is_none() {
        eprintln!("chat evidence: the {} lookup could not be read", lookup.source);
    }
    if !lookup.unmatched.is_empty() {
        result.lines.insert(0, format!(
            "UNKNOWN FILTER: {} exists in no list of this inventory. The records below are NOT restricted by it. Say so.",
            lookup.unmatched.join(", ")
        ));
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
