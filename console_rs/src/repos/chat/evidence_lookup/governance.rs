//! Rule violations, cost and documents.

use super::*;
use crate::repos::overview::VULNERABLE_SQL;

pub(super) async fn findings(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut parts = lookup.names.clone();
    parts.extend(target_filter_text(lookup));
    let scope = if parts.is_empty() { String::from("the whole estate") } else { parts.join(", ") };
    let closed = lookup.states.iter().any(|s| s == "closed");
    let mut result = LookupResult::new(
        lookup,
        format!("{} rule findings of {scope} | {}", if closed { "resolved" } else { "open" }, period_text(lookup)),
    );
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
    // Only the rules of FDAI store the type. What Azure Policy and Defender found names just the resource.
    condition.push_str(&type_condition(lookup, "f.resource_ref", false));
    let order = "CASE f.severity WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 WHEN 'low' THEN 3 ELSE 4 END";
    let sqls = [
        format!("SELECT f.severity, count(*), count(DISTINCT f.resource_ref) FROM ontology_finding f WHERE {condition} GROUP BY 1 ORDER BY min({order})"),
        format!("SELECT f.rule_id, f.severity, count(*), COALESCE(max(f.details->>'reason'), ''), \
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
            "Of these, vulnerabilities as the dashboard counts them (a known CVE, too many rights, or open to the internet): {} findings on {} resources. With a CVE number: {} findings, {} different CVE numbers. This is the number for how many vulnerabilities there are.",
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
        result.lines.push(format!(
            "- {} | {} | {count} findings | {} | {shown}{}",
            cell_str(r, 0), cell_str(r, 1), cell_str(r, 3),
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
    result
}

/// Only days that the collector stored per service and day are amounts. Rows without such a day come
/// from an earlier collector that put a part of a month on one day, so they are never added up.
pub(super) async fn costs(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut lookup = lookup.clone();
    if lookup.last_minutes == 0 && lookup.since.is_empty() {
        lookup.last_minutes = 30 * 24 * 60;
    }
    let lookup = &lookup;
    let mut result = LookupResult::new(lookup, format!("Azure cost | {}", period_text(lookup)));
    let (from, to) = period(lookup);
    let day = |bound: String| format!("({bound} AT TIME ZONE 'Asia/Seoul')::date");
    let mut condition = String::from("true");
    if let Some(from) = from {
        condition.push_str(&format!(" AND c.event_day >= {}", day(from)));
    }
    if let Some(to) = to {
        condition.push_str(&format!(" AND c.event_day < {}", day(to)));
    }
    if !lookup.names.is_empty() {
        condition.push_str(&format!(
            " AND ({})",
            lookup.names.iter().map(|n| format!("c.service_id ILIKE {}", quote_like_contains(n))).collect::<Vec<_>>().join(" OR ")
        ));
    }
    let base = format!("FROM cost_observation_current c JOIN cost_observation o USING (observation_id) WHERE {condition}");
    let sqls = [
        format!("SELECT c.currency, sum(o.amount)::numeric(18,2), count(DISTINCT c.event_day), min(c.event_day)::text, max(c.event_day)::text {base} GROUP BY 1 ORDER BY 2 DESC"),
        format!("SELECT c.service_id, c.currency, sum(o.amount)::numeric(18,2), count(*) OVER () {base} GROUP BY 1, 2 ORDER BY 3 DESC, 1 LIMIT 40"),
        format!("SELECT c.event_day::text, c.currency, sum(o.amount)::numeric(18,2) {base} GROUP BY 1, 2 ORDER BY 1 LIMIT 120"),
        String::from("SELECT count(*) FROM cost_observation o WHERE NOT EXISTS (SELECT 1 FROM cost_observation_current c WHERE c.observation_id = o.observation_id) \
                      AND o.source_uri <> 'azure://cost-management/daily-by-service'"),
        String::from("SELECT COALESCE(to_char(max(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') FROM cost_observation_current"),
    ];
    let refs: Vec<&str> = sqls.iter().map(String::as_str).collect();
    let Ok(read) = db.query_many_readonly(&refs).await else {
        return result.failed();
    };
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
    }
    result.lines.push(String::from("By service, highest first:"));
    for r in &read[1].rows {
        result.lines.push(format!("  - {} | {} {}", cell_str(r, 0), cell_str(r, 2), cell_str(r, 1)));
        result.identifier(&cell_str(r, 0));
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
        });
    }
    if !lookup.resource_groups.is_empty() || matches!(lookup.group_by.as_str(), "resource" | "group") {
        result.lines.push(String::from("Cost is stored per service and day only. Say that a split per resource or resource group is not available here."));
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
    for r in hits {
        result.lines.push(format!("- {} | source {}{} | {}", cell_str(r, 1), cell_str(r, 2), missing_words(&wanted, &cell_str(r, 7)), cell_str(r, 3)));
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
    use super::missing_words;

    #[test]
    fn a_section_names_the_searched_words_it_lacks() {
        assert_eq!(missing_words(&["failover", "runbook"], "01"), " | does NOT mention: failover");
        assert!(missing_words(&["runbook"], "1").is_empty());
    }
}
