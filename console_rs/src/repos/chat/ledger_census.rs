//! Complete counts of the operating ledgers, plus an exact lookup of the targets a question names.
//!
//! The evidence lists next to this module are capped, so counting their rows gives the cap, not the
//! ledger. Every total that an answer states MUST come from here or from another SQL aggregate.

use super::*;
use crate::repos::overview::{hil_park_pending_predicate_sql, incident_state_sql};

const NAMED_TARGET_LIMIT: usize = 4;
const NAMED_ROW_LIMIT: usize = 8;

#[derive(Debug, Clone, Default)]
pub struct ChatIncidentGroup {
    pub state: String,
    pub severity: String,
    pub vertical: String,
    pub count: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ChatApprovalGroup {
    /// `waiting` is the only status a person can still act on. `expired` was never decided.
    pub status: String,
    pub rule_id: String,
    pub action_type: String,
    pub count: i64,
    pub last_expires_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatNamedIncident {
    pub incident_number: String,
    pub state: String,
    pub severity: String,
    pub vertical: String,
    pub opened_at: String,
    pub title: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatNamedChange {
    pub change_type: String,
    pub effective_at: String,
    pub name: String,
    pub target_id: String,
}

/// What the ledgers hold about one identifier that the question names. A failed read is `None`,
/// which is not the same as zero rows.
#[derive(Debug, Clone, Default)]
pub struct ChatNamedTarget {
    pub name: String,
    pub in_current_inventory: Option<bool>,
    pub incidents_total: Option<i64>,
    pub incidents: Vec<ChatNamedIncident>,
    pub changes_total: Option<i64>,
    pub changes: Vec<ChatNamedChange>,
}

#[derive(Debug, Clone, Default)]
pub struct ChatLedgerCensus {
    pub incident_groups: Option<Vec<ChatIncidentGroup>>,
    pub approval_groups: Option<Vec<ChatApprovalGroup>>,
    /// Per-resource cost samples. They are a part of the spend, never a total.
    pub cost_samples: Option<i64>,
    /// Resources per subscription, by display name where the inventory holds one.
    pub resources_by_subscription: Vec<(String, i64)>,
    pub named_targets: Vec<ChatNamedTarget>,
}

impl ChatLedgerCensus {
    /// Open incidents summed per value that `key` selects, largest first.
    #[must_use]
    pub fn open_incidents_by(&self, key: fn(&ChatIncidentGroup) -> &str) -> Vec<(String, i64)> {
        let mut sums: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
        for group in self.incident_groups.iter().flatten() {
            if is_open_incident_state(&group.state) {
                *sums.entry(key(group).to_string()).or_insert(0) += group.count;
            }
        }
        let mut rows: Vec<(String, i64)> = sums.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rows
    }
}

/// Identifiers in the question that can name one resource or incident: ASCII tokens that join parts
/// with a hyphen or mix letters and digits. They select an exact lookup and decide nothing else, so
/// a token that names nothing costs one empty read.
#[must_use]
pub fn named_target_tokens(prompt: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in prompt.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))) {
        let token = raw.trim_matches(['-', '_', '.']).to_ascii_lowercase();
        let has_letter = token.bytes().any(|b| b.is_ascii_alphabetic());
        let has_digit = token.bytes().any(|b| b.is_ascii_digit());
        if !(5..=90).contains(&token.len())
            || !has_letter
            || token.starts_with("cve-")
            || !(has_digit || token.matches('-').count() >= 2)
            || out.contains(&token)
        {
            continue;
        }
        out.push(token);
        if out.len() == NAMED_TARGET_LIMIT {
            break;
        }
    }
    out
}

fn incident_groups_sql() -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=only the shared state expression is inserted
    format!(
        "SELECT st, projected_severity, projected_vertical, count(*) FROM ( \
         SELECT {} AS st, projected_severity, projected_vertical FROM operator_incident_projection \
         WHERE {}) i GROUP BY 1, 2, 3 ORDER BY 4 DESC",
        incident_state_sql!(),
        crate::repos::overview::CURRENT_INCIDENT_PREDICATE_SQL
    )
}

/// One row per status, rule and action. The status is the recorded decision when there is one, then
/// the stored terminal status, then whether the approval window has passed.
const APPROVAL_GROUPS_SQL: &str = concat!(
    "SELECT CASE WHEN ",
    hil_park_pending_predicate_sql!(),
    " THEN 'waiting' ELSE COALESCE( \
       (SELECT NULLIF(lower(dec.value->>'decision'), '') FROM state_kv dec \
        WHERE dec.key = 'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) LIMIT 1), \
       NULLIF(NULLIF(lower(kv.value->>'status'), 'pending'), ''), 'expired') END, \
     COALESCE(NULLIF(kv.value->>'rule_id', ''), kv.value->'rule'->>'id', ''), \
     COALESCE(NULLIF(kv.value->>'action_type', ''), kv.value->'action'->>'action_type', ''), \
     count(*), \
     COALESCE(to_char(max(CASE WHEN kv.value->'approval_context'->>'expires_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' \
       THEN (kv.value->'approval_context'->>'expires_at')::timestamptz END) AT TIME ZONE 'UTC', \
       'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
     FROM state_kv kv WHERE kv.key LIKE 'hil_park:%' GROUP BY 1, 2, 3 ORDER BY 4 DESC"
);

const RESOURCES_BY_SUBSCRIPTION_SQL: &str =
    "SELECT COALESCE(NULLIF(s.properties->>'name', ''), r.scope_id), r.n \
     FROM (SELECT split_part(id, '/', 1) AS scope_id, count(*) AS n FROM ontology_resource \
           WHERE object_type = 'Resource' GROUP BY 1) r \
     LEFT JOIN ontology_resource s ON s.id = r.scope_id AND s.properties->>'type' = 'subscription' \
     ORDER BY 2 DESC";

/// Matches `token` as a whole path segment or word, so `aks-1` does not find `aks-10`.
fn whole_token_pattern(token: &str) -> String {
    pg_quote_literal(&format!(
        "(^|[^a-z0-9_.-]){}($|[^a-z0-9_.-])",
        token.replace('.', "\\.")
    ))
}

async fn named_target(db: &DbHandle, token: String) -> ChatNamedTarget {
    let literal = pg_quote_literal(&token);
    let pattern = whole_token_pattern(&token);
    // The resource itself, not a leftover child whose path still carries the name.
    let last_segment = pg_quote_literal(&format!("(^|/){}$", token.replace('.', "\\.")));
    let inventory_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the token is a quoted literal
        "SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource' \
         AND (lower(properties->>'name') = {literal} \
              OR lower(id) ~ {last_segment})"
    );
    let incident_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the token is a quoted literal
        "SELECT COALESCE(canonical_incident_number, correlation_id), {}, projected_severity, \
         projected_vertical, COALESCE(canonical_opened_at, ''), \
         COALESCE(history->0->'entry'->>'title', ''), count(*) OVER () \
         FROM operator_incident_projection \
         WHERE valid_to_seq IS NULL AND has_canonical_incident \
         AND (lower(canonical_incident_number) = {literal} OR lower(canonical_incident_id) = {literal} \
              OR lower(correlation_id) = {literal} OR lower(search_document) ~ {pattern}) \
         ORDER BY last_seq DESC LIMIT {NAMED_ROW_LIMIT}",
        incident_state_sql!()
    );
    let change_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the token is a quoted literal
        "SELECT properties->>'change_type', COALESCE(properties->>'effective_at', ''), \
         COALESCE(properties->>'name', ''), COALESCE(properties->>'target_resource_id', ''), \
         count(*) OVER () \
         FROM ontology_resource WHERE object_type = 'Change' \
         AND COALESCE(properties->>'change_type', '') <> '' \
         AND lower(properties->>'target_resource_id') ~ {pattern} \
         ORDER BY 2 DESC LIMIT {NAMED_ROW_LIMIT}"
    );
    let (inventory, incidents, changes) = tokio::join!(
        db.query_single_readonly(&inventory_sql),
        db.query_single_readonly(&incident_sql),
        db.query_single_readonly(&change_sql),
    );
    let window_total = |rows: &[Vec<Option<String>>], col: usize| {
        rows.first().and_then(|r| cell_i64(r, col)).unwrap_or(0)
    };
    let mut target = ChatNamedTarget {
        name: token,
        in_current_inventory: inventory
            .ok()
            .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
            .map(|n| n > 0),
        ..Default::default()
    };
    if let Ok(res) = incidents {
        target.incidents_total = Some(window_total(&res.rows, 6));
        target.incidents = res
            .rows
            .iter()
            .map(|r| ChatNamedIncident {
                incident_number: cell_str(r, 0),
                state: cell_str(r, 1),
                severity: cell_str(r, 2),
                vertical: cell_str(r, 3),
                opened_at: cell_str(r, 4),
                title: cell_str(r, 5),
            })
            .collect();
    }
    if let Ok(res) = changes {
        target.changes_total = Some(window_total(&res.rows, 4));
        target.changes = res
            .rows
            .iter()
            .map(|r| ChatNamedChange {
                change_type: cell_str(r, 0),
                effective_at: cell_str(r, 1),
                name: cell_str(r, 2),
                target_id: cell_str(r, 3),
            })
            .collect();
    }
    target
}

pub(super) async fn query_ledger_census(db: &DbHandle, prompt: &str) -> ChatLedgerCensus {
    let incident_sql = incident_groups_sql();
    let (incidents, approvals, cost_samples, by_subscription, named_targets) = tokio::join!(
        db.query_single_readonly(&incident_sql),
        db.query_single_readonly(APPROVAL_GROUPS_SQL),
        db.query_single_readonly(
            "SELECT count(*) FROM ontology_resource WHERE object_type = 'CostObservation'"
        ),
        db.query_single_readonly(RESOURCES_BY_SUBSCRIPTION_SQL),
        futures_util::future::join_all(
            named_target_tokens(prompt)
                .into_iter()
                .map(|token| named_target(db, token))
        ),
    );
    ChatLedgerCensus {
        incident_groups: incidents.ok().map(|res| {
            res.rows
                .iter()
                .map(|r| ChatIncidentGroup {
                    state: cell_str(r, 0),
                    severity: cell_str(r, 1),
                    vertical: cell_str(r, 2),
                    count: cell_i64(r, 3).unwrap_or(0),
                })
                .collect()
        }),
        approval_groups: approvals.ok().map(|res| {
            res.rows
                .iter()
                .map(|r| ChatApprovalGroup {
                    status: cell_str(r, 0),
                    rule_id: cell_str(r, 1),
                    action_type: cell_str(r, 2),
                    count: cell_i64(r, 3).unwrap_or(0),
                    last_expires_at: cell_str(r, 4),
                })
                .collect()
        }),
        cost_samples: cost_samples
            .ok()
            .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0))),
        resources_by_subscription: by_subscription
            .ok()
            .map(|r| {
                r.rows
                    .iter()
                    .map(|row| (cell_str(row, 0), cell_i64(row, 1).unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default(),
        named_targets,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_target_tokens_keep_identifiers_and_drop_words() {
        assert_eq!(
            named_target_tokens("aks-sample-01에 연결된 INC-10421 상태와 rg-does-not-exist 확인"),
            vec!["aks-sample-01", "inc-10421", "rg-does-not-exist"]
        );
        assert!(named_target_tokens("/risks 현재 화면 리스크와 read-only 상태를 요약해 줘").is_empty());
        assert!(named_target_tokens("How many incidents are open right now?").is_empty());
        assert_eq!(
            named_target_tokens("a-1-x b-2-xx c-3-xx d-4-xx e-5-xx").len(),
            NAMED_TARGET_LIMIT
        );
    }

    #[test]
    fn whole_token_pattern_escapes_dots_and_quotes_the_literal() {
        assert_eq!(
            whole_token_pattern("vm.a-1"),
            pg_quote_literal("(^|[^a-z0-9_.-])vm\\.a-1($|[^a-z0-9_.-])")
        );
    }

    #[test]
    fn open_incidents_are_summed_without_resolved_ones() {
        let group = |state: &str, severity: &str, count| ChatIncidentGroup {
            state: state.into(),
            severity: severity.into(),
            vertical: "resilience".into(),
            count,
        };
        let census = ChatLedgerCensus {
            incident_groups: Some(vec![
                group("open", "high", 59),
                group("in_progress", "high", 1),
                group("open", "critical", 1),
                group("resolved", "high", 2),
            ]),
            ..Default::default()
        };
        assert_eq!(
            census.open_incidents_by(|g| &g.severity),
            vec![("high".to_string(), 60), ("critical".to_string(), 1)]
        );
    }
}
