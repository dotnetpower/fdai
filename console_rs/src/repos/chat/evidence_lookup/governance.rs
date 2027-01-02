// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Rule violations, cost and documents.

use super::rule_names::{self, Named};
use super::*;
use crate::repos::overview::VULNERABLE_SQL;

/// Puts rule IDs in the place of rule names. The second list holds what no rule is called, each with names
/// that come close. `None` when the rules could not be read.
async fn with_rule_ids(db: &DbHandle, lookup: &EvidenceLookup) -> Option<(EvidenceLookup, Vec<(String, Vec<String>)>)> {
    // The plan can put the name of a rule into the search words instead.
    let words = Some(lookup.text.trim()).filter(|text| lookup.names.is_empty() && !text.is_empty());
    if lookup.names.iter().map(String::as_str).chain(words).all(|name| rule_names::find(name, &[]) == Named::NoRuleName) {
        return Some((lookup.clone(), Vec::new()));
    }
    let read = db
        .query_single_readonly(
            "SELECT DISTINCT ON (rule_id) rule_id, COALESCE(details->>'observation', '') FROM ontology_finding ORDER BY rule_id, detected_at DESC",
        )
        .await
        .ok()?;
    let stored: Vec<(String, String)> = read.rows.iter().map(|r| (cell_str(r, 0), cell_str(r, 1))).collect();
    let (mut names, mut unknown) = (Vec::new(), Vec::new());
    for name in &lookup.names {
        match rule_names::find(name, &stored) {
            Named::NoRuleName => names.push(name.clone()),
            Named::Rules(ids) => names.extend(ids),
            Named::Unknown(near) => unknown.push((name.clone(), near)),
        }
    }
    // Search words can also be a subject, such as "network", so they never turn into "not found".
    if let Some(Named::Rules(ids)) = words.map(|text| rule_names::find(text, &stored)) {
        names = ids;
    }
    Some((EvidenceLookup { names, ..lookup.clone() }, unknown))
}

/// A name that no rule has says nothing about violations, so it must never read as zero.
fn unknown_rule_line(name: &str, near: &[String]) -> String {
    let near = if near.is_empty() {
        String::from("No rule has a similar name. Point to the operating rules screen, which can search them.")
    } else {
        format!("Rules with a similar name: {}. Offer these names.", near.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", "))
    };
    format!("NO RULE IS CALLED \"{name}\". This is not zero violations: say that no rule with this name was found. {near}")
}

pub(super) async fn findings(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let asked = lookup;
    let Some((lookup, unknown)) = with_rule_ids(db, asked).await else {
        return LookupResult::new(asked, "rule findings").failed();
    };
    let lookup = &lookup;
    let unknown_lines: Vec<String> = unknown.iter().map(|(name, near)| unknown_rule_line(name, near)).collect();
    if lookup.names.is_empty() && !unknown.is_empty() {
        let mut result = LookupResult::new(asked, format!("rules called {}", asked.names.join(", ")));
        result.name_not_found = true;
        result.lines = unknown_lines;
        for name in unknown.iter().flat_map(|(name, near)| near.iter().chain([name])) {
            result.identifier(name);
        }
        return result;
    }
    let mut parts = lookup.names.clone();
    parts.extend(target_filter_text(lookup));
    let scope = if parts.is_empty() { String::from("the whole estate") } else { parts.join(", ") };
    let closed = lookup.states.iter().any(|s| s == "closed");
    let mut result = LookupResult::new(
        lookup,
        format!("{} rule findings of {scope} | {}", if closed { "resolved" } else { "open" }, period_text(lookup)),
    );
    result.lines.extend(unknown_lines);
    let mut condition = format!(
        "f.state {} 'resolved'{}",
        if closed { "=" } else { "<>" },
        period_sql(lookup, if closed { "f.resolved_at" } else { "f.detected_at" })
    );
    if !lookup.names.is_empty() {
        let list = sql_list(&lookup.names);
        condition.push_str(&format!(
            " AND (lower(f.rule_id) IN ({list}) OR regexp_replace(lower(f.resource_ref), '^.*/', '') IN ({list}) \
              OR lower(f.details->>'resource_name') IN ({list}) \
              OR EXISTS (SELECT 1 FROM jsonb_array_elements_text(CASE jsonb_typeof(f.details->'cve_ids') WHEN 'array' THEN f.details->'cve_ids' ELSE '[]' END) c(id) WHERE lower(c.id) IN ({list})))"
        ));
    }
    if !lookup.resource_groups.is_empty() {
        condition.push_str(&format!(" AND lower(split_part(f.resource_ref, '/', 3)) IN ({})", sql_list(&lookup.resource_groups)));
    }
    condition.push_str(&subscription_sql(lookup, "f.resource_ref"));
    // Only the rules of FDAI store the type. What Azure Policy and Defender found names just the resource.
    condition.push_str(&type_condition(lookup, "f.resource_ref", false));
    let order = "CASE f.severity WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 WHEN 'low' THEN 3 ELSE 4 END";
    let sqls = [
        format!("SELECT f.severity, count(*), count(DISTINCT f.resource_ref) FROM ontology_finding f WHERE {condition} GROUP BY 1 ORDER BY min({order})"),
        format!("SELECT f.rule_id, f.severity, count(*), COALESCE(max(f.details->>'reason'), max(f.details->>'observation'), ''), \
                 array_to_string((array_agg(DISTINCT f.resource_ref))[1:200], chr(10)), sum(count(*)) OVER ()::bigint, \
                 to_char(max(f.detected_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), count(DISTINCT f.resource_ref) \
                 FROM ontology_finding f WHERE {condition} GROUP BY 1, 2 ORDER BY min({order}), 3 DESC, 1 LIMIT 40"),
        format!("SELECT COALESCE(NULLIF(split_part(f.resource_ref, '/', 3), ''), '-'), count(*) FROM ontology_finding f \
                 WHERE {condition} GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 20"),
        format!("SELECT count(*), count(DISTINCT resource_ref), COALESCE(sum(cves), 0)::bigint, \
                 (SELECT count(DISTINCT upper(c.id)) FROM ontology_finding f, jsonb_array_elements_text(CASE jsonb_typeof(f.details->'cve_ids') WHEN 'array' THEN f.details->'cve_ids' ELSE '[]' END) c(id) WHERE {condition}) \
                 FROM (SELECT f.resource_ref, (CASE jsonb_typeof(f.details->'cve_ids') WHEN 'array' THEN f.details->'cve_ids' ELSE '[]' END <> '[]')::int AS cves \
                       FROM ontology_finding f WHERE {condition} AND {VULNERABLE_SQL}) v"),
    ];
    let refs: Vec<&str> = sqls.iter().map(String::as_str).collect();
    let Ok(read) = db.query_many_readonly(&refs).await else {
        return result.failed();
    };
    let rules = &read[1].rows;
    let total = rows_total(rules, 5);
    result.total = Some(total);
    note_record_start(db, lookup, &mut result, FIRST_RECORD_SQL, "FDAI").await;
    if result.before_records {
        return result;
    }
    if rules.is_empty() {
        result.lines.push(String::from("No finding matches. This is a measured zero, not proof that everything is safe."));
        if !lookup.names.is_empty() {
            let near = estate::resources(db, &EvidenceLookup { source: String::from("resource"), names: lookup.names.clone(), ..EvidenceLookup::default() }).await;
            if near.total == Some(0) {
                result.lines.extend(near.lines);
            }
        }
        return result;
    }
    let severities: Vec<(String, i64)> = read[0].rows.iter().map(|r| (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect();
    result.totals.extend(severity_totals(("", ""), &severities));
    result.lines.push(format!(
        "Complete count by severity: {}",
        read[0].rows.iter().map(|r| format!("{} {} on {} resources", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0), cell_i64(r, 2).unwrap_or(0))).collect::<Vec<_>>().join("; ")
    ));
    result.lines.push(format!(
        "By resource group{}: {}",
        if read[2].rows.len() == 20 { " (the 20 with the most)" } else { "" },
        read[2].rows.iter().map(|r| format!("{} {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect::<Vec<_>>().join("; ")
    ));
    if let Some(r) = read[3].rows.first() {
        let n = |i: usize| cell_i64(r, i).unwrap_or(0);
        result.lines.push(format!(
            "Of these, vulnerabilities as the dashboard counts them (a known CVE, too many rights, or open to the internet): {} findings on {} resources. With a CVE number: {} findings, {} different CVE numbers. The dashboard counts findings. The number of the vulnerability screen also has images and code, so it differs.",
            n(0), n(1), n(2), n(3)
        ));
    }
    let more = total - rules.iter().map(|r| cell_i64(r, 2).unwrap_or(0)).sum::<i64>();
    if more > 0 {
        result.lines.push(format!("The 40 rules below hold {} of the findings. {more} findings of other rules are not listed.", total - more));
    }
    for r in rules {
        let count = cell_i64(r, 2).unwrap_or(0);
        result.listed += usize::try_from(count).unwrap_or(0);
        let all = cell_str(r, 4);
        // Two resources with the same name are two resources: each keeps its own entry.
        let resources: Vec<NamedResource<'_>> = all
            .split('\n')
            .map(|id| NamedResource { id, name: id.rsplit('/').next().unwrap_or(id).to_string(), beside: String::new() })
            .collect();
        let labels = distinct_resource_labels(&resources);
        let affected = usize::try_from(cell_i64(r, 7).unwrap_or(0)).unwrap_or(0);
        let shown = labels.iter().take(12).cloned().collect::<Vec<_>>().join(", ");
        let id = cell_str(r, 0);
        let names = rule_names::names_of(&id, &cell_str(r, 3));
        let called = if names.is_empty() {
            String::new()
        } else {
            format!(" (called {} on the screens; use that name)", names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" or "))
        };
        result.lines.push(format!(
            "- {id}{called} | {} | {count} findings | {} | {shown}{}",
            cell_str(r, 1), cell_str(r, 3),
            if affected > 12 { format!(" and {} more", affected - 12) } else { String::new() }
        ));
        result.identifier(&cell_str(r, 0));
        for (resource, label) in resources.iter().zip(&labels).take(12) {
            result.identifier(&resource.name);
            result.identifier(label);
        }
        let at = cell_str(r, 6);
        if at > result.observed_at {
            result.observed_at = at;
        }
    }
    result.lines.extend(left_out(db).await);
    result
}

/// The resource groups that people left out of the recommendations.
async fn left_out(db: &DbHandle) -> Option<String> {
    let sql = format!(
        "SELECT COALESCE((SELECT string_agg(g, ', ' ORDER BY g) FROM state_kv, \
         jsonb_array_elements_text(value->'config'->'excluded_resource_groups') g WHERE key = {}), '')",
        pg_quote_literal(crate::repos::advisor::CONFIG_KV_KEY)
    );
    let read = db.query_single_readonly(&sql).await.ok()?;
    let groups = cell_str(read.rows.first()?, 0);
    Some(if groups.is_empty() {
        String::from("Resource groups that people left out of the recommendations: none.")
    } else {
        format!("Resource groups that people left out of the recommendations: {groups}. Only the recommendations skip them: their rule violations are still in the counts above.")
    })
}

/// Only days that the collector stored per service and day are amounts. Rows without such a day come
/// from an earlier collector that put a part of a month on one day, so they are never added up.
pub(super) async fn costs(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut lookup = lookup.clone();
    if lookup.last_minutes == 0 && lookup.since.is_empty() {
        lookup.last_minutes = 30 * 24 * 60;
    }
    let lookup = &lookup;
    let of: Vec<&str> = lookup.subscriptions.iter().map(|s| s.name.as_str()).collect();
    let of = if of.is_empty() { String::new() } else { format!(" of subscription {}", of.join(", ")) };
    let mut result = LookupResult::new(lookup, format!("Azure cost{of} | {}", period_text(lookup)));
    let (from, to) = period(lookup);
    let day = |bound: String| format!("(({bound}) AT TIME ZONE 'Asia/Seoul')::date");
    let mut condition = String::from("true");
    if let Some(from) = from {
        condition.push_str(&format!(" AND c.event_day >= {}", day(from)));
    }
    if let Some(to) = to {
        condition.push_str(&format!(" AND c.event_day < {}", day(to)));
    }
    let named = if lookup.names.is_empty() { String::new() } else {
        format!(
            " AND ({})",
            lookup.names.iter().map(|n| format!("c.service_id ILIKE {}", quote_like_contains(n))).collect::<Vec<_>>().join(" OR ")
        )
    };
    let named = named + &subscription_sql(lookup, "c.scope_id");
    condition.push_str(&named);
    let base = format!("FROM cost_observation_current c JOIN cost_observation o USING (observation_id) WHERE {condition}");
    let sqls = [
        format!("SELECT c.currency, sum(o.amount)::numeric(18,2), count(DISTINCT c.event_day), min(c.event_day)::text, max(c.event_day)::text {base} GROUP BY 1 ORDER BY 2 DESC"),
        format!("SELECT c.service_id, c.currency, sum(o.amount)::numeric(18,2), count(*) OVER () {base} GROUP BY 1, 2 ORDER BY 3 DESC, 1 LIMIT 40"),
        format!("SELECT c.event_day::text, c.currency, sum(o.amount)::numeric(18,2) {base} GROUP BY 1, 2 ORDER BY 1 LIMIT 120"),
        String::from("SELECT count(*) FROM cost_observation o WHERE NOT EXISTS (SELECT 1 FROM cost_observation_current c WHERE c.observation_id = o.observation_id) \
                      AND o.source_uri <> 'azure://cost-management/daily-by-service'"),
        String::from("SELECT COALESCE(to_char(max(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') FROM cost_observation_current"),
        // The days of the period beside as many days right before them, for "what rose".
        format!(
            "WITH w AS (SELECT min(c.event_day) AS f, max(c.event_day) AS t FROM cost_observation_current c WHERE {condition}), \
             d AS (SELECT c.service_id AS s, c.currency AS u, c.event_day AS day, c.event_day >= w.f AS cur, o.amount AS a \
               FROM cost_observation_current c JOIN cost_observation o USING (observation_id), w \
               WHERE c.event_day BETWEEN w.f - (w.t - w.f + 1) AND w.t{named}), \
             n AS (SELECT count(DISTINCT day) FILTER (WHERE cur) = max(w.t - w.f + 1) AND count(DISTINCT day) FILTER (WHERE NOT cur) = max(w.t - w.f + 1) AS whole, \
               (max(w.t) - max(w.f) + 1)::bigint AS days FROM d, w) \
             SELECT s, u, COALESCE(sum(a) FILTER (WHERE cur), 0)::numeric(18,2), COALESCE(sum(a) FILTER (WHERE NOT cur), 0)::numeric(18,2), \
               (COALESCE(sum(a) FILTER (WHERE cur), 0) - COALESCE(sum(a) FILTER (WHERE NOT cur), 0))::numeric(18,2), n.days \
             FROM d, n WHERE n.whole GROUP BY 1, 2, n.days ORDER BY 5 DESC, 1"
        ),
    ];
    let refs: Vec<&str> = sqls.iter().map(String::as_str).collect();
    let Ok(read) = db.query_many_readonly(&refs).await else {
        return result.failed();
    };
    result.settings_unheld = !lookup.resource_groups.is_empty() || matches!(lookup.group_by.as_str(), "resource" | "group");
    result.observed_at = read[4].rows.first().map(|r| cell_str(r, 0)).unwrap_or_default();
    let old = rows_total(&read[3].rows, 0);
    if read[0].rows.is_empty() {
        result.total = Some(0);
        result.lines.push(String::from("No usable cost per day is stored for this period. This is NOT a cost of zero."));
        if old > 0 {
            result.lines.push(format!(
                "{old} older cost records exist, but they cannot be used: an earlier version of the collector stored a part of the month as the cost of one day. The corrected collector has not stored a day yet. Say that the amount is not known, name this reason, give no amount, and point to Cost Management in the Azure portal for the exact figure."
            ));
        }
        return result;
    }
    result.total = Some(rows_total(&read[1].rows, 3));
    result.listed = read[1].rows.len();
    for r in &read[0].rows {
        result.lines.push(format!("Total {} {} for the {} days that have data ({} to {}). The newest two days can still rise.",
            cell_str(r, 1), cell_str(r, 0), cell_i64(r, 2).unwrap_or(0), cell_str(r, 3), cell_str(r, 4)));
        let (sum, days) = (format!("{} {}", cell_str(r, 1), cell_str(r, 0)), format!("{} ~ {}", cell_str(r, 3), cell_str(r, 4)));
        result.totals.push((format!("합계 {sum} ({days}). 최근 이틀 비용은 더 늘 수 있습니다"), format!("total {sum} ({days}). The newest two days can still rise")));
    }
    result.lines.push(String::from("By service, highest first:"));
    for r in &read[1].rows {
        result.lines.push(format!("  - {} | {} {}", cell_str(r, 0), cell_str(r, 2), cell_str(r, 1)));
        result.identifier(&cell_str(r, 0));
    }
    if let Some(days) = read[5].rows.first().and_then(|r| cell_i64(r, 5)) {
        let rows = &read[5].rows;
        result.lines.push(format!("Change by service, these {days} days beside the {days} days right before them, largest increase first. The newest two days can still rise:"));
        // The largest increases and the largest decreases decide. What lies between hardly changed.
        for (_, r) in rows.iter().enumerate().filter(|(i, _)| *i < 12 || i + 5 >= rows.len()) {
            result.lines.push(format!("  - {} | {} {} | before {} | change {}", cell_str(r, 0), cell_str(r, 2), cell_str(r, 1), cell_str(r, 3), cell_str(r, 4)));
        }
    }
    result.lines.push(format!(
        "By day: {}",
        read[2].rows.iter().map(|r| format!("{} {} {}", cell_str(r, 0), cell_str(r, 2), cell_str(r, 1))).collect::<Vec<_>>().join("; ")
    ));
    let currencies: BTreeSet<String> = read[2].rows.iter().map(|r| cell_str(r, 1)).collect();
    for currency in currencies.into_iter().take(3) {
        result.series.push(LookupSeries {
            resource: String::from("Azure"),
            metric: format!("cost ({currency})"),
            points: read[2].rows.iter().filter(|r| cell_str(r, 1) == currency)
                .filter_map(|r| Some((cell_str(r, 0), cell_str(r, 2).parse().ok()?))).collect(),
            ..LookupSeries::default()
        });
    }
    if result.settings_unheld {
        result.lines.push(String::from("These records hold the cost per service and day only. The split per resource or resource group comes from the read of Azure below. Without one, say that the split is not known."));
    }
    result
}

/// The searched words that a section doesn't hold. `held` has a `0` for each of them.
fn missing_words(wanted: &[&str], held: &str) -> String {
    let missing: Vec<&str> = wanted.iter().zip(held.chars()).filter(|(_, sign)| *sign == '0').map(|(word, _)| *word).collect();
    if missing.is_empty() { String::new() } else { format!(" | does NOT mention: {}", missing.join(", ")) }
}

pub(super) async fn documents(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let words = [lookup.text.clone(), lookup.names.join(" ")].join(" ");
    let words = words.trim();
    let mut result = LookupResult::new(lookup, format!("uploaded documents about \"{words}\""));
    let wanted: Vec<&str> = words
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| w.chars().count() >= 2)
        .take(12)
        .collect();
    let terms: Vec<String> = wanted.iter().map(|w| quote_like_contains(w)).collect();
    let score = if terms.is_empty() {
        String::from("0")
    } else {
        terms.iter().map(|t| format!("(k.text ILIKE {t} OR k.metadata->>'title' ILIKE {t})::int")).collect::<Vec<_>>().join(" + ")
    };
    // One sign for each searched word: 1 when the section holds it.
    let held = if terms.is_empty() {
        String::from("''")
    } else {
        terms.iter().map(|t| format!("(k.text ILIKE {t} OR k.metadata->>'title' ILIKE {t})::int::text")).collect::<Vec<_>>().join(" || ")
    };
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT k.doc_id, COALESCE(k.metadata->>'title', k.doc_id), k.source_ref, left(k.text, 1500), ({score}) AS hits, count(*) OVER (), \
         to_char(k.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), {held}, \
         count(*) FILTER (WHERE ({score}) > 0) OVER () FROM knowledge_chunk k ORDER BY hits DESC, k.created_at DESC LIMIT 4"
    );
    let Ok(read) = db.query_single_readonly(&sql).await else {
        return result.failed();
    };
    let stored = rows_total(&read.rows, 5);
    let hits: Vec<&Vec<Option<String>>> = read.rows.iter().filter(|r| cell_i64(r, 4).unwrap_or(0) > 0 || terms.is_empty()).collect();
    result.total = Some(if terms.is_empty() { stored } else { rows_total(&read.rows, 8) });
    result.listed = hits.len();
    result.lines.push(format!("{stored} text sections of uploaded documents are stored in total."));
    if hits.is_empty() {
        result.lines.push(String::from("None contains the searched words. Say that this organization uploaded no document about it, and that a runbook can be uploaded on the knowledge screen. General advice must be marked as general advice."));
        return result;
    }
    if hits.iter().all(|r| cell_str(r, 7).contains('0')) {
        result.lines.push(String::from(
            "NO section holds all of the searched words. A section without the words of the subject is not about it: then say that no document about it was uploaded, and name the found one only as another document."
        ));
    }
    let is_outside = |r: &Vec<Option<String>>| crate::repos::outside_documents::is_outside_document(&cell_str(r, 0));
    let originals = if hits.iter().any(|r| is_outside(r)) { crate::repos::outside_documents::originals(db).await } else { std::collections::HashMap::new() };
    if !originals.is_empty() {
        result.lines.push(String::from("A section with an original was read from a page outside FDAI. When the answer uses it, name the document as a link to its original and say the day it was read."));
    }
    for r in hits {
        let original = originals.get(&cell_str(r, 0)).map_or(String::new(), |(link, at)| format!(" | original {link} | read {}", fdai_http_runtime::format_utc_rfc3339(u64::try_from(at / 1000).unwrap_or(0)).chars().take(10).collect::<String>()));
        result.lines.push(format!("- {} | source {}{original}{} | {}", cell_str(r, 1), cell_str(r, 2), missing_words(&wanted, &cell_str(r, 7)), cell_str(r, 3)));
        result.identifier(&cell_str(r, 1));
        result.identifier(&cell_str(r, 0));
        let at = cell_str(r, 6);
        if at > result.observed_at {
            result.observed_at = at;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[test]
    fn a_section_names_the_searched_words_it_lacks() {
        assert_eq!(missing_words(&["failover", "runbook"], "01"), " | does NOT mention: failover");
        assert!(missing_words(&["runbook"], "1").is_empty());
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn violations_are_found_by_the_rule_name_and_an_unknown_name_is_no_zero() {
        let graph = TestGraph::create("chat_rule_names", &[], &[]).await;
        graph
            .run(
                "ALTER TABLE ontology_finding ADD COLUMN details jsonb, ADD COLUMN resolved_at timestamptz; \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) \
                 SELECT r, 'resource:rg-shop/st' || i, 'medium', 'open', jsonb_build_object('observation', o), now() \
                 FROM (VALUES (1, 'defender.assessment.storage-accounts-should-restrict-network-access', 'Storage accounts should restrict network access'), \
                              (2, 'azure-policy.00000000-0000-0000-0000-000000000001', 'Azure Policy NonCompliant: Widgets should rotate their keys')) v(i, r, o)",
            )
            .await;
        let of = |names: &[&str]| EvidenceLookup {
            source: String::from("finding"),
            names: names.iter().map(ToString::to_string).collect(),
            ..EvidenceLookup::default()
        };
        let korean = findings(&graph.db, &of(&["스토리지 계정 네트워크 접근 제한 없음"])).await;
        let of_azure = findings(&graph.db, &of(&["Widgets should rotate their keys"])).await;
        let unknown = findings(&graph.db, &of(&["스토리지 네트워크 차단 정책"])).await;
        let mixed = findings(&graph.db, &of(&["Widgets should rotate their keys", "없는 규칙 이름"])).await;
        let words = |text: &str| EvidenceLookup { text: text.to_string(), ..of(&[]) };
        let in_words = findings(&graph.db, &words("스토리지 계정 네트워크 접근 제한 없음")).await;
        let subject = findings(&graph.db, &words("네트워크 보안")).await;
        let clean = findings(&graph.db, &of(&["Key Vault 영구 삭제 보호 기준"])).await;
        graph.remove().await;

        assert_eq!((korean.total, of_azure.total), (Some(1), Some(1)), "{:?} {:?}", korean.lines, of_azure.lines);
        assert!(korean.lines.iter().any(|l| l.contains("called \"스토리지 계정 네트워크 접근 제한 없음\"")), "{:?}", korean.lines);
        assert_eq!((unknown.total, unknown.name_not_found), (None, true), "{:?}", unknown.lines);
        assert!(unknown.lines[0].contains("not zero violations") && unknown.lines[0].contains("스토리지 계정 네트워크 접근 제한 없음"), "{:?}", unknown.lines);
        assert!(mixed.total == Some(1) && mixed.lines[0].contains("없는 규칙 이름"), "{:?}", mixed.lines);
        assert_eq!((in_words.total, subject.total), (Some(1), Some(2)), "a subject keeps every rule");
        assert_eq!((clean.total, clean.name_not_found), (Some(0), false), "a known rule without violations is a real zero");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_document_of_another_place_brings_its_original_and_the_day() {
        let graph = TestGraph::create("chat_originals", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz); \
                 CREATE TABLE IF NOT EXISTS knowledge_chunk (chunk_id text, doc_id text, text text, source_ref text, metadata jsonb, created_at timestamptz DEFAULT now()); \
                 INSERT INTO knowledge_chunk (chunk_id, doc_id, text, source_ref, metadata) VALUES \
                   ('1', 'src-a-1', 'Gateway failover steps', '/governance/documents?doc=src-a-1', '{\"title\": \"Failover\"}'), \
                   ('2', 'udoc-b', 'Gateway contacts', '/governance/documents?doc=udoc-b', '{\"title\": \"Contacts\"}'); \
                 INSERT INTO state_kv (key, value) VALUES ('operator-state:governance:document-sources:v1', \
                   '{\"sources\": {\"src-a\": {\"read_at_ms\": 1798848000000, \"documents\": [{\"doc_id\": \"src-a-1\", \"link\": \"https://wiki.example.com/failover\"}]}}}')",
            )
            .await;
        let found = documents(&graph.db, &EvidenceLookup { source: String::from("document"), text: String::from("gateway"), ..EvidenceLookup::default() }).await;
        graph.remove().await;
        let line = |title: &str| found.lines.iter().find(|line| line.starts_with(&format!("- {title}"))).cloned().unwrap_or_default();
        assert!(line("Failover").contains("| original https://wiki.example.com/failover | read 2027-01-02 |"), "{:?}", found.lines);
        assert!(!line("Contacts").is_empty() && !line("Contacts").contains("original"), "{:?}", found.lines);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_groups_that_are_left_out_of_the_recommendations_are_named() {
        let graph = TestGraph::create("chat_left_out", &[], &[]).await;
        graph.run("CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz)").await;
        let none = left_out(&graph.db).await.unwrap_or_default();
        graph
            .run("INSERT INTO state_kv (key, value) VALUES ('settings:advisor:config:v1', '{\"config\": {\"excluded_resource_groups\": [\"rg-lab\", \"rg-demo\"]}}')")
            .await;
        let two = left_out(&graph.db).await.unwrap_or_default();
        graph.remove().await;
        assert!(none.ends_with(": none."), "{none}");
        assert!(two.contains(": rg-demo, rg-lab. Only"), "{two}");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn costs_of_the_last_days_are_read_and_a_split_by_group_stays_open() {
        let graph = TestGraph::create("chat_costs", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE cost_observation (observation_id text, amount numeric, source_uri text); \
                 CREATE TABLE cost_observation_current (observation_id text, service_id text, currency text, event_day date, recorded_at timestamptz); \
                 INSERT INTO cost_observation SELECT 'o' || d, 10, 'azure://cost-management/daily-by-service' FROM generate_series(1, 20) d; \
                 INSERT INTO cost_observation_current SELECT 'o' || d, 'Storage', 'USD', (now() AT TIME ZONE 'Asia/Seoul')::date - d, now() FROM generate_series(1, 20) d",
            )
            .await;
        let of = |last_minutes: i64, by: &str| EvidenceLookup { source: String::from("cost"), last_minutes, group_by: by.to_string(), ..EvidenceLookup::default() };
        let week = costs(&graph.db, &of(7 * 24 * 60, "service")).await;
        graph.run("UPDATE cost_observation SET amount = 1 WHERE observation_id IN (SELECT observation_id FROM cost_observation_current WHERE event_day < (now() AT TIME ZONE 'Asia/Seoul')::date - 7)").await;
        let risen = costs(&graph.db, &of(7 * 24 * 60, "service")).await;
        graph.run("UPDATE cost_observation SET amount = 10").await;
        let by_group = costs(&graph.db, &of(0, "group")).await;
        graph.remove().await;

        assert_eq!((week.total, week.settings_unheld), (Some(1), false), "{:?}", week.lines);
        assert!(week.lines[0].starts_with("Total 70.00 USD for the 7 days"), "{}", week.lines[0]);
        assert!(risen.lines.iter().any(|l| l == "  - Storage | 70.00 USD | before 7.00 | change 63.00"), "{:?}", risen.lines);
        // Nothing is stored before these 20 days, so there is nothing to compare them with.
        assert!(!by_group.lines.iter().any(|l| l.contains("Change by service")), "{:?}", by_group.lines);
        assert_eq!((by_group.total, by_group.settings_unheld), (Some(1), true), "{:?}", by_group.lines);
        assert!(by_group.lines[0].starts_with("Total 200.00 USD for the 20 days"), "{}", by_group.lines[0]);
    }
}
