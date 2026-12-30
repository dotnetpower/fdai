// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shared SQL definitions for the overview panels: open incidents, resource scope, resource
//! category and dashboard time buckets. Each figure has one definition here so two places on the
//! same screen cannot count the same thing differently.

use crate::db::quote_like_contains;
use fdai_adapter_postgres::pg_quote_literal;

/// Rows of `operator_incident_projection` that are the current version of a real incident. Every
/// list and count MUST use it: superseded rows and rows without a canonical incident count the same
/// incident twice.
///
/// `inc-corr-` records came from violated rules. A violated rule is a finding, so such a record is
/// an incident only when a person worked on it.
macro_rules! current_incident_sql {
    () => {
        concat!(
            "valid_to_seq IS NULL AND has_canonical_incident AND ",
            fdai_http_runtime::real_incident_sql!(),
            " AND (correlation_id NOT LIKE 'inc-corr-%' OR EXISTS (SELECT 1 FROM state_kv w \
         WHERE w.key LIKE 'console\\_v1:operations:intervention:%' \
         AND w.value->>'correlation_id' IN (correlation_id, canonical_incident_id, canonical_incident_number)))"
        )
    };
}
pub(crate) use current_incident_sql;

/// [`current_incident_sql`] for queries that are built with `format!`.
pub(crate) const CURRENT_INCIDENT_PREDICATE_SQL: &str = current_incident_sql!();

/// [`fdai_http_runtime::real_incident_sql`] for queries that are built with `format!`.
pub(crate) const REAL_INCIDENT_SQL: &str = fdai_http_runtime::real_incident_sql!();

pub(crate) use fdai_http_runtime::incident_state_sql;

/// [`incident_state_sql`] for queries that are built with `format!`.
pub(crate) const INCIDENT_STATE_SQL: &str = incident_state_sql!();

/// Total and open incident counts under [`CURRENT_INCIDENT_PREDICATE_SQL`]. The live pulse and the
/// overview summary share it.
pub(crate) const INCIDENT_COUNTS_SQL: &str = concat!(
    "SELECT count(*), count(*) FILTER (WHERE ",
    incident_state_sql!(),
    " NOT IN ('resolved', 'closed')) FROM operator_incident_projection WHERE ",
    current_incident_sql!()
);

/// Resource group of an `ontology_resource` row. Role assignments and the group itself carry it
/// only in the id path.
pub(super) const RESOURCE_GROUP_EXPR_SQL: &str = "COALESCE(\
     NULLIF(properties->'properties'->>'resourceGroup', ''), \
     NULLIF(properties->>'resource_group', ''), \
     substring(id from '(?i)/resource-?groups?/([^/]+)'), '')";

/// Resource counts per group. Names are grouped without regard to case, as Azure treats them.
pub(super) fn resource_group_counts_sql(where_sql: &str, limit: u32) -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=where_sql is a predicate built by the helpers below
    format!(
        "SELECT max(rg), count(*) FROM (SELECT {RESOURCE_GROUP_EXPR_SQL} AS rg \
         FROM ontology_resource {where_sql}) g WHERE rg <> '' \
         GROUP BY LOWER(rg) ORDER BY count(*) DESC, 1 ASC LIMIT {limit}"
    )
}

/// Filter value for the resources that belong to no resource group. An Azure group name cannot end
/// with a period, and the route accepts this value unchanged.
pub(super) const NO_RESOURCE_GROUP: &str = "none.";

/// Every group of the filtered list with its resources and its problems, problems first. The map of
/// the resources screen reads the resources of one group only when it is opened.
pub(super) fn resource_bands_sql(where_sql: &str, problem_sql: &str) -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=both predicates are built by the helpers of this module
    format!(
        "SELECT max(rg), count(*), count(*) FILTER (WHERE problem), string_agg(DISTINCT scope, ',') \
         FROM (SELECT {RESOURCE_GROUP_EXPR_SQL} AS rg, {problem_sql} AS problem, substring(id FROM '^scope-[^/]+') AS scope \
         FROM ontology_resource {where_sql}) g \
         GROUP BY LOWER(rg) ORDER BY 3 DESC, LOWER(max(rg)) = '', 2 DESC, 1 ASC LIMIT 5000"
    )
}

pub(super) fn resource_group_match_sql(resource_group: &str) -> String {
    if resource_group.trim() == NO_RESOURCE_GROUP {
        return format!("{RESOURCE_GROUP_EXPR_SQL} = ''");
    }
    let q = pg_quote_literal(resource_group.trim());
    format!("LOWER({RESOURCE_GROUP_EXPR_SQL}) = LOWER({q})")
}

/// Predicate for the scope selector, whose value is either a subscription or a resource group. A
/// group matches by its exact name, so the scoped figures equal the count shown in the selector.
pub(super) fn resource_scope_match_sql(scope: &str) -> String {
    let scope = scope.trim();
    let q_exact = pg_quote_literal(scope);
    let scope_hash = super::subscription_scope_hash(scope);
    let q_hash = pg_quote_literal(&scope_hash);
    let q_hash_like = quote_like_contains(&scope_hash);
    let q_path_like = quote_like_contains(&format!("/subscriptions/{scope}/"));
    let rg_match = resource_group_match_sql(scope);
    format!(
        "(COALESCE(properties->>'subscription_id', '') = {q_exact} \
         OR COALESCE(properties->'properties'->>'subscriptionId', '') = {q_exact} \
         OR id = {q_hash} \
         OR id ILIKE {q_hash_like} ESCAPE '\\' \
         OR id || '/' ILIKE {q_path_like} ESCAPE '\\' \
         OR {rg_match})"
    )
}

/// Predicate for a stored resource reference (`expr`, for example `resource_ref`) that lies in the
/// selected subscription or resource group. A reference is a stored id, an ARM id, or a longer key
/// that carries one, such as `service-health:scope-<hash>:<event>`.
pub(crate) fn resource_ref_scope_sql(expr: &str, scope: &str) -> String {
    let scope = scope.trim().to_ascii_lowercase();
    let q_hash = quote_like_contains(&super::subscription_scope_hash(&scope));
    let q_path = quote_like_contains(&format!("/subscriptions/{scope}/"));
    let q_group = pg_quote_literal(&scope);
    // fdai-ignore: fdai.rust.sql-format-string reason=expr is a column expression and the values are quoted
    format!(
        "({expr} ILIKE {q_hash} ESCAPE '\\' \
         OR {expr} || '/' ILIKE {q_path} ESCAPE '\\' \
         OR substring(LOWER({expr}) from '/resource-?groups?/([^/]+)') = {q_group})"
    )
}

/// ` AND` [`resource_ref_scope_sql`] for a picked subscription or resource group. Empty for `all`.
pub(super) fn and_in_scope_sql(expr: &str, scope: &str) -> String {
    if scope == "all" {
        return String::new();
    }
    format!(" AND {}", resource_ref_scope_sql(expr, scope))
}

/// Predicate for the incidents that name the selected subscription anywhere in their history. The
/// overview, the incident list and the report share it, so they count the same incidents.
pub(crate) fn incident_scope_sql(scope: &str) -> String {
    let q_scope = quote_like_contains(scope.trim());
    let q_hash = quote_like_contains(&super::subscription_scope_hash(scope));
    // fdai-ignore: fdai.rust.sql-format-string reason=only quoted literals are inserted
    format!(
        "(COALESCE(search_document, '') ILIKE {q_scope} ESCAPE '\\' \
         OR COALESCE(search_document, '') ILIKE {q_hash} ESCAPE '\\' \
         OR COALESCE(history::text, '') ILIKE {q_scope} ESCAPE '\\' \
         OR COALESCE(history::text, '') ILIKE {q_hash} ESCAPE '\\')"
    )
}

/// Category keys in match order: the first match wins, so every resource has exactly one category
/// and the category counts add up to the total. The agent detector leaves a profile on every
/// container app it looked at; only a profile with a finding (not `abstain`) makes it an AI agent.
const RESOURCE_CATEGORIES: &[(&str, &str)] = &[
    (
        "agent",
        "object_type = 'WorkloadAgent' \
         OR COALESCE(properties->>'type', '') ILIKE '%ai-agent%' \
         OR COALESCE(properties->>'type', '') ILIKE '%workload-agent%' \
         OR COALESCE(properties->>'type', '') ILIKE '%llm-agent%' \
         OR COALESCE(properties->>'type', '') ILIKE '%self-hosted-llm%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%microsoft.app/agents%' \
         OR COALESCE(properties->'agent_profile'->>'confidence', \
              properties->'properties'->'agent_profile'->>'confidence', 'abstain') <> 'abstain' \
         OR properties ? 'self_hosted_llm_profile' \
         OR properties->'properties' ? 'self_hosted_llm_profile'",
    ),
    (
        "vm",
        "(COALESCE(properties->>'type', '') ILIKE '%virtual-machine%' \
         OR COALESCE(properties->>'type', '') ILIKE '%virtualmachine%' \
         OR COALESCE(properties->>'type', '') ILIKE '%compute.vm%' \
         OR COALESCE(properties->>'type', '') ILIKE '%vm-scale-set%' \
         OR COALESCE(properties->>'type', '') ILIKE '%vmss%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%virtualmachines%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%virtualmachinescalesets%') \
         AND COALESCE(properties->'properties'->>'providerType', '') NOT ILIKE '%/extensions%' \
         AND COALESCE(properties->>'type', '') NOT ILIKE '%vm-extension%'",
    ),
    (
        "aks",
        "COALESCE(properties->>'type', '') ILIKE '%aks%' \
         OR COALESCE(properties->>'type', '') ILIKE '%kubernetes%' \
         OR COALESCE(properties->>'type', '') ILIKE '%container%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%containerservice%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%containerregistry%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%microsoft.app/%'",
    ),
    (
        "db",
        "COALESCE(properties->>'type', '') ILIKE '%postgres%' \
         OR COALESCE(properties->>'type', '') ILIKE '%redis%' \
         OR COALESCE(properties->>'type', '') ILIKE '%sql%' \
         OR COALESCE(properties->>'type', '') ILIKE '%database%' \
         OR COALESCE(properties->>'type', '') ILIKE '%cosmos%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%dbforpostgresql%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%cache%'",
    ),
    (
        "network",
        "COALESCE(properties->>'type', '') ILIKE '%network%' \
         OR COALESCE(properties->>'type', '') ILIKE '%nsg%' \
         OR COALESCE(properties->>'type', '') ILIKE '%vnet%' \
         OR COALESCE(properties->>'type', '') ILIKE '%subnet%' \
         OR COALESCE(properties->>'type', '') ILIKE '%dns%' \
         OR COALESCE(properties->>'type', '') ILIKE '%gateway%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%microsoft.network/%'",
    ),
    (
        "security",
        "COALESCE(properties->>'type', '') ILIKE '%identity%' \
         OR COALESCE(properties->>'type', '') ILIKE '%authorization%' \
         OR COALESCE(properties->>'type', '') ILIKE '%vault%' \
         OR COALESCE(properties->>'type', '') ILIKE '%secret-store%' \
         OR COALESCE(properties->>'type', '') ILIKE '%security%' \
         OR object_type IN ('PolicyArtifact', 'FrameworkControl')",
    ),
    (
        "storage",
        "COALESCE(properties->>'type', '') ILIKE '%storage%' \
         OR COALESCE(properties->>'type', '') ILIKE '%disk%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%microsoft.storage/%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%compute/disks%'",
    ),
    (
        "telemetry",
        "COALESCE(properties->>'type', '') ILIKE '%monitor%' \
         OR COALESCE(properties->>'type', '') ILIKE '%insight%' \
         OR COALESCE(properties->>'type', '') ILIKE '%observability%' \
         OR COALESCE(properties->>'type', '') ILIKE '%loganalytics%' \
         OR COALESCE(properties->>'type', '') ILIKE '%log-workspace%' \
         OR COALESCE(properties->>'type', '') ILIKE '%costmanagement%' \
         OR COALESCE(properties->>'type', '') ILIKE '%diagnostic%' \
         OR COALESCE(properties->>'type', '') ILIKE '%alert%' \
         OR COALESCE(properties->>'type', '') ILIKE '%action-group%' \
         OR COALESCE(properties->>'type', '') ILIKE '%data-collection%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%microsoft.insights/%' \
         OR COALESCE(properties->'properties'->>'providerType', '') ILIKE '%operationalinsights%'",
    ),
];

/// Category of an `ontology_resource` row, or `other`. The chip counts, the category filter and the
/// category on each listed resource all come from this expression.
pub(super) fn resource_category_sql() -> String {
    let arms: String = RESOURCE_CATEGORIES
        .iter()
        .map(|(key, cond)| format!("WHEN ({cond}) THEN '{key}' "))
        .collect();
    format!("CASE {arms}ELSE 'other' END")
}

/// Canonical category key for a type filter value, or `None` when the value names a concrete type.
pub(super) fn resource_category_key(raw: &str) -> Option<&'static str> {
    Some(match raw.trim().to_ascii_lowercase().as_str() {
        "agent"
        | "ai-agent"
        | "workload-agent"
        | "llm-agent"
        | "self-hosted-llm"
        | "self-hosted-llm-endpoint" => "agent",
        "vm" | "compute" | "virtual-machine" | "virtualmachine" | "vmss" => "vm",
        "aks" | "kubernetes" | "k8s" => "aks",
        "db" => "db",
        "network" => "network",
        "security" => "security",
        "storage" => "storage",
        "telemetry" | "monitor" => "telemetry",
        "other" => "other",
        _ => return None,
    })
}

/// SQL for the bucket width in seconds: the finest step that still covers the whole recorded span
/// in at most 12 buckets, never wider than the step of the selected window.
pub(super) fn dashboard_bucket_step_sql(window_step_secs: i64) -> String {
    const STEPS: &[i64] = &[1, 10, 60, 180, 600, 3600, 14400, 86400];
    let arms: String = STEPS
        .iter()
        .filter(|s| **s < window_step_secs)
        .map(|s| format!("WHEN span_s <= {} THEN {s} ", s * 10))
        .collect();
    if arms.is_empty() {
        return format!("{window_step_secs}");
    }
    format!("CASE {arms}ELSE {window_step_secs} END")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incident_counts_use_the_current_canonical_incident_condition() {
        assert!(INCIDENT_COUNTS_SQL.ends_with(CURRENT_INCIDENT_PREDICATE_SQL));
    }

    #[test]
    fn incident_state_ignores_a_manual_state_that_is_older_than_the_last_transition() {
        assert!(INCIDENT_COUNTS_SQL.contains(INCIDENT_STATE_SQL));
        assert!(INCIDENT_STATE_SQL.contains("iv.updated_at >= COALESCE((SELECT max("));
        assert!(INCIDENT_STATE_SQL.ends_with("projected_state)"));
    }

    #[test]
    fn category_filter_and_counts_share_one_expression() {
        let case_sql = resource_category_sql();
        for key in [
            "agent",
            "vm",
            "aks",
            "db",
            "network",
            "security",
            "storage",
            "telemetry",
            "other",
        ] {
            assert!(case_sql.contains(&format!("'{key}'")), "{key}");
            assert_eq!(
                super::super::part1_resourcefilter::resource_type_clause(key),
                format!("(({case_sql}) = '{key}')")
            );
        }
        assert_eq!(resource_category_key("compute.vm"), None);
    }

    #[test]
    fn group_scope_matches_the_exact_name_only() {
        let sql = resource_scope_match_sql("rg-app");
        assert!(sql.contains("= LOWER('rg-app')"), "{sql}");
        assert!(!sql.contains("'%rg-app%'"), "{sql}");
    }

    #[test]
    fn bucket_step_never_exceeds_the_window_step() {
        assert_eq!(dashboard_bucket_step_sql(1), "1");
        let month = dashboard_bucket_step_sql(259_200);
        assert!(
            month.starts_with("CASE WHEN span_s <= 10 THEN 1 "),
            "{month}"
        );
        assert!(month.ends_with("ELSE 259200 END"), "{month}");
        let quarter_hour = dashboard_bucket_step_sql(180);
        assert!(!quarter_hour.contains("THEN 180 "), "{quarter_hour}");
    }
}
