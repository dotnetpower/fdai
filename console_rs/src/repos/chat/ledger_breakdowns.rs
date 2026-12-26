//! Complete counts per dimension: what an answer or a chart needs for "how many per X".
//!
//! The answer text and the chart both read these rows, so they cannot disagree. A failed read is
//! `None`, which is not the same as zero rows.

use super::*;
use crate::repos::overview::incident_state_sql;

/// Named changes read per kind and day.
const RECENT_CHANGE_NAMES: usize = 12;
const FINDING_RESOURCES_LISTED: usize = 16;

/// Azure resources that share a type, state, location, group and subscription scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatResourceCell {
    pub resource_type: String,
    /// Raw provider value. Empty means that no state was collected.
    pub state: String,
    /// Empty means that the resource has no location of its own.
    pub location: String,
    pub resource_group: String,
    pub count: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatFindingResource {
    pub resource_ref: String,
    /// Name and type from the inventory. Empty when the resource is no longer in it.
    pub name: String,
    pub resource_type: String,
    pub count: i64,
    /// Findings with high or critical severity.
    pub severe: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatFindingResources {
    pub rows: Vec<ChatFindingResource>,
    /// Every resource with at least one open finding, also those that `rows` leaves out.
    pub resources_total: i64,
}

/// Recorded changes of one kind in one KST day, or in one KST hour of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatChangeCount {
    /// `create`, `update` or `delete`.
    pub kind: String,
    /// `YYYY-MM-DD` in KST.
    pub day: String,
    /// `HH` in KST. `None` is the total of the day.
    pub hour: Option<String>,
    pub changes: i64,
    pub resources: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatNamedRecentChange {
    pub kind: String,
    pub day: String,
    /// `HH:MM` in KST.
    pub time: String,
    pub target_id: String,
    pub in_current_inventory: bool,
}

/// Resources of one type that something uses, and those that nothing uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatAttachment {
    pub resource_type: String,
    pub attached: i64,
    pub detached: i64,
    pub detached_names: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatClosedIncidents {
    /// KST day of the closing entry. Empty when the ledger holds no closing time.
    pub day: String,
    pub reason: String,
    pub count: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ChatLedgerBreakdowns {
    pub resource_cells: Option<Vec<ChatResourceCell>>,
    pub finding_resources: Option<ChatFindingResources>,
    /// Newest first: 31 days by day, and the last 48 hours also by hour.
    pub changes: Option<Vec<ChatChangeCount>>,
    /// Created and deleted resources of today and yesterday, newest first.
    pub recent_changes: Option<Vec<ChatNamedRecentChange>>,
    pub attachments: Option<Vec<ChatAttachment>>,
    pub closed_incidents: Option<Vec<ChatClosedIncidents>>,
    /// Names that Defender gives to its assessments. The rule id is a shortened form of the name.
    pub assessment_names: Vec<(String, String)>,
    /// The current KST hour as `HH` and the last 31 KST days, today first. Both come from the
    /// database that dates the rows above.
    pub hour_kst: String,
    pub days_kst: Vec<String>,
}

const RESOURCE_CELLS_SQL: &str =
    "SELECT COALESCE(NULLIF(trim(properties->>'type'), ''), object_type), \
     COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), \
              NULLIF(trim(properties->'properties'->>'status'), ''), \
              NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), ''), \
     lower(COALESCE(trim(properties->>'location'), '')), \
     CASE WHEN split_part(id, '/', 2) = 'resource-group' THEN split_part(id, '/', 3) ELSE '' END, \
     count(*) \
     FROM ontology_resource WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%' \
     GROUP BY 1, 2, 3, 4 ORDER BY 5 DESC, 1, 2, 3, 4";

/// Reads the changes once. `effective_at` is the time that Azure reports for the change.
macro_rules! dated_changes_cte {
    () => {
        "WITH c AS (SELECT properties->>'change_type' AS kind, \
         properties->>'target_resource_id' AS target, \
         (properties->>'effective_at')::timestamptz AT TIME ZONE 'Asia/Seoul' AS at_kst \
         FROM ontology_resource WHERE object_type = 'Change' \
         AND properties->>'change_type' IN ('create', 'update', 'delete') \
         AND properties->>'effective_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T'), \
         clock AS (SELECT now() AT TIME ZONE 'Asia/Seoul' AS kst) "
    };
}

const CHANGE_COUNTS_SQL: &str = concat!(
    dated_changes_cte!(),
    "SELECT kind, to_char(at_kst, 'YYYY-MM-DD') AS day, NULL AS hour, count(*), \
     count(DISTINCT target), (SELECT to_char(kst, 'HH24') || ' ' || string_agg(to_char(kst - n * interval '1 day', 'YYYY-MM-DD'), ' ' ORDER BY n) \
      FROM clock, generate_series(0, 30) AS n GROUP BY kst) \
     FROM c, clock WHERE at_kst >= date_trunc('day', kst) - interval '30 days' GROUP BY 1, 2 \
     UNION ALL \
     SELECT kind, to_char(at_kst, 'YYYY-MM-DD'), to_char(at_kst, 'HH24'), count(*), \
     count(DISTINCT target), '' \
     FROM c, clock WHERE at_kst >= date_trunc('hour', kst) - interval '47 hours' GROUP BY 1, 2, 3 \
     ORDER BY 2 DESC, 3 DESC NULLS FIRST, 1"
);

/// A resource counts once per kind and day. Resources come before their child settings.
fn recent_changes_sql() -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=only a constant is inserted
    format!(
        "{} SELECT kind, day, to_char(at_kst, 'HH24:MI'), target, \
         EXISTS (SELECT 1 FROM ontology_resource r WHERE r.object_type = 'Resource' AND r.id = target) \
         FROM (SELECT kind, day, target, at_kst, row_number() OVER (PARTITION BY kind, day \
               ORDER BY (target ~ '/providers/[^/]+/[^/]+/[^/]+$' AND target NOT LIKE '%/microsoft.eventgrid/%') DESC, at_kst DESC) AS rn \
               FROM (SELECT kind, to_char(c.at_kst, 'YYYY-MM-DD') AS day, target, max(c.at_kst) AS at_kst \
                     FROM c, clock WHERE kind IN ('create', 'delete') \
                     AND c.at_kst >= date_trunc('day', kst) - interval '1 day' GROUP BY 1, 2, 3) d) n \
         WHERE rn <= {RECENT_CHANGE_NAMES} ORDER BY kind, day DESC, rn",
        dated_changes_cte!()
    )
}

/// Types whose ARM record says whether something uses them.
const ATTACHMENTS_SQL: &str =
    "SELECT t, count(*) FILTER (WHERE used), count(*) FILTER (WHERE NOT used), \
     COALESCE(string_agg(name, ', ' ORDER BY name) FILTER (WHERE NOT used), '') \
     FROM (SELECT properties->>'type' AS t, COALESCE(properties->>'name', id) AS name, \
           CASE properties->>'type' \
             WHEN 'network.public-ip' THEN COALESCE(p->'ipConfiguration', p->'natGateway', 'null'::jsonb) <> 'null'::jsonb \
             WHEN 'disk' THEN lower(COALESCE(p->>'diskState', '')) NOT IN ('unattached', '') \
             ELSE COALESCE(p->'virtualMachine', p->'privateEndpoint', p->'privateLinkService', 'null'::jsonb) <> 'null'::jsonb \
           END AS used \
           FROM (SELECT id, properties, properties->'properties'->'properties' AS p FROM ontology_resource \
                 WHERE object_type = 'Resource' \
                 AND properties->>'type' IN ('network.public-ip', 'disk', 'network.interface')) r \
           WHERE jsonb_typeof(p) = 'object') u GROUP BY 1 ORDER BY 1";

fn finding_resources_sql() -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=only a constant is inserted
    format!(
        "SELECT f.resource_ref, f.n, f.severe, f.total, COALESCE(r.properties->>'name', ''), \
         COALESCE(r.properties->>'type', '') \
         FROM (SELECT resource_ref, count(*) AS n, \
               count(*) FILTER (WHERE lower(severity) IN ('critical', 'high')) AS severe, \
               count(*) OVER () AS total \
               FROM ontology_finding WHERE state = 'open' GROUP BY 1 \
               ORDER BY 2 DESC, 3 DESC, 1 LIMIT {FINDING_RESOURCES_LISTED}) f \
         LEFT JOIN ontology_resource r ON r.id = f.resource_ref ORDER BY 2 DESC, 3 DESC, 1"
    )
}

const CLOSED_INCIDENTS_SQL: &str = concat!(
    "SELECT day, reason, count(*) FROM (SELECT \
     CASE WHEN closing->>'recorded_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' THEN \
       to_char((closing->>'recorded_at')::timestamptz AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD') ELSE '' END AS day, \
     COALESCE(NULLIF(closing->>'reason', ''), NULLIF(closing->>'to_state', ''), closing->>'state', '') AS reason \
     FROM (SELECT ",
    incident_state_sql!(),
    " AS st, (SELECT h->'entry' FROM jsonb_array_elements( \
         CASE WHEN jsonb_typeof(history) = 'array' THEN history ELSE '[]'::jsonb END) WITH ORDINALITY AS e(h, n) \
       WHERE COALESCE(NULLIF(h->'entry'->>'to_state', ''), h->'entry'->>'state') IN ('resolved', 'closed') ORDER BY n DESC LIMIT 1) AS closing \
     FROM operator_incident_projection WHERE ",
    "((",
    crate::repos::overview::current_incident_sql!(),
    ") OR (valid_to_seq IS NULL AND has_canonical_incident \
       AND history->-1->'entry'->>'reason' = 'reclassified_as_finding'))",
    ") i WHERE st IN ('resolved', 'closed')) d GROUP BY 1, 2 ORDER BY 1 DESC, 3 DESC"
);

const ASSESSMENT_NAMES_SQL: &str =
    "SELECT rule_id, min(details->>'observation') FROM ontology_finding \
     WHERE rule_id LIKE 'defender.assessment.%' AND COALESCE(details->>'observation', '') <> '' \
       AND length(details->>'observation') <= 160 \
     GROUP BY 1 HAVING count(DISTINCT details->>'observation') = 1";

fn rows<T>(
    result: Result<fdai_adapter_postgres::PgQueryResult, String>,
    map: impl Fn(&Vec<Option<String>>) -> T,
) -> Option<Vec<T>> {
    result.ok().map(|res| res.rows.iter().map(map).collect())
}

pub(super) async fn query_ledger_breakdowns(db: &DbHandle) -> ChatLedgerBreakdowns {
    let finding_sql = finding_resources_sql();
    let recent_sql = recent_changes_sql();
    let (cells, findings, changes, recent, attachments, closed, names) = tokio::join!(
        db.query_single_readonly(RESOURCE_CELLS_SQL),
        db.query_single_readonly(&finding_sql),
        db.query_single_readonly(CHANGE_COUNTS_SQL),
        db.query_single_readonly(&recent_sql),
        db.query_single_readonly(ATTACHMENTS_SQL),
        db.query_single_readonly(CLOSED_INCIDENTS_SQL),
        db.query_single_readonly(ASSESSMENT_NAMES_SQL),
    );
    let clock = changes
        .as_ref()
        .ok()
        .and_then(|res| res.rows.iter().map(|r| cell_str(r, 5)).find(|now| !now.is_empty()))
        .unwrap_or_default();
    let mut clock = clock.split(' ').map(String::from);
    let hour_kst = clock.next().unwrap_or_default();
    ChatLedgerBreakdowns {
        resource_cells: rows(cells, |r| ChatResourceCell {
            resource_type: cell_str(r, 0),
            state: cell_str(r, 1),
            location: cell_str(r, 2),
            resource_group: cell_str(r, 3),
            count: cell_i64(r, 4).unwrap_or(0),
        }),
        finding_resources: findings.ok().map(|res| ChatFindingResources {
            resources_total: res.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(0),
            rows: res
                .rows
                .iter()
                .map(|r| ChatFindingResource {
                    resource_ref: cell_str(r, 0),
                    count: cell_i64(r, 1).unwrap_or(0),
                    severe: cell_i64(r, 2).unwrap_or(0),
                    name: cell_str(r, 4),
                    resource_type: cell_str(r, 5),
                })
                .collect(),
        }),
        changes: rows(changes, |r| ChatChangeCount {
            kind: cell_str(r, 0),
            day: cell_str(r, 1),
            hour: Some(cell_str(r, 2)).filter(|h| !h.is_empty()),
            changes: cell_i64(r, 3).unwrap_or(0),
            resources: cell_i64(r, 4).unwrap_or(0),
        }),
        recent_changes: rows(recent, |r| ChatNamedRecentChange {
            kind: cell_str(r, 0),
            day: cell_str(r, 1),
            time: cell_str(r, 2),
            target_id: cell_str(r, 3),
            in_current_inventory: cell_str(r, 4).starts_with('t'),
        }),
        attachments: rows(attachments, |r| ChatAttachment {
            resource_type: cell_str(r, 0),
            attached: cell_i64(r, 1).unwrap_or(0),
            detached: cell_i64(r, 2).unwrap_or(0),
            detached_names: cell_str(r, 3),
        }),
        closed_incidents: rows(closed, |r| ChatClosedIncidents {
            day: cell_str(r, 0),
            reason: cell_str(r, 1),
            count: cell_i64(r, 2).unwrap_or(0),
        }),
        assessment_names: rows(names, |r| (cell_str(r, 0), cell_str(r, 1))).unwrap_or_default(),
        hour_kst,
        days_kst: clock.collect(),
    }
}
