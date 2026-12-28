//! Findings of the detailed report: what is listed, and the complete counts next to the lists.

use super::*;
use crate::repos::overview::{
    hil_park_pending_predicate_sql, incident_scope_sql, resource_ref_scope_sql,
    CURRENT_INCIDENT_PREDICATE_SQL,
};

/// Rows that a report lists per tier. The tier totals count every finding in scope.
const LISTED_PER_TIER: usize = 60;
/// Vulnerabilities that only the Defender for Cloud summary names.
const LISTED_DEFENDER_CVES: usize = 60;

/// Resource that an approval request targets.
const HIL_TARGET_SQL: &str = "COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', '')";
/// Resource of an analyzer finding.
const ANALYZER_REF_SQL: &str = "COALESCE(value->>'resource_ref', value->>'target_resource_ref', value->'finding'->>'resource_ref', '')";

/// `AND` predicate that keeps the rows of one subscription or resource group. Empty for all.
fn and_in_scope(expr: &str, scope: Option<&str>) -> String {
    scope.map(|scope| format!(" AND {}", resource_ref_scope_sql(expr, scope))).unwrap_or_default()
}

/// `WHERE` body of the inventory resources in scope.
pub(super) fn resources_where(scope: Option<&str>) -> String {
    let Some(scope) = scope else {
        return String::from("object_type = 'Resource'");
    };
    let q_exact = pg_quote_literal(scope);
    let in_scope = resource_ref_scope_sql("id", scope);
    // fdai-ignore: fdai.rust.sql-format-string reason=only quoted literals are inserted
    format!(
        "object_type = 'Resource' AND ({in_scope} \
         OR COALESCE(properties->>'subscription_id', '') = {q_exact} \
         OR COALESCE(properties->'properties'->>'subscriptionId', '') = {q_exact})"
    )
}

/// `WHERE` body of the current incidents in scope.
pub(super) fn incidents_where(scope: Option<&str>) -> String {
    match scope {
        Some(scope) => format!("{CURRENT_INCIDENT_PREDICATE_SQL} AND {}", incident_scope_sql(scope)),
        None => CURRENT_INCIDENT_PREDICATE_SQL.to_string(),
    }
}

/// `WHERE` body of the pending approvals in scope.
pub(super) fn pending_approvals_where(scope: Option<&str>) -> String {
    format!("{}{}", hil_park_pending_predicate_sql!(), and_in_scope(HIL_TARGET_SQL, scope))
}

/// `WHERE` body of the current analyzer findings in scope.
pub(super) fn analyzer_findings_where(scope: Option<&str>) -> String {
    format!(
        "key LIKE 'runtime:analyzer-finding-current:%' AND {}{}",
        fdai_http_runtime::real_finding_sql!(),
        and_in_scope(ANALYZER_REF_SQL, scope)
    )
}

/// `WHERE` body of the open findings in scope.
pub(super) fn open_findings_where(scope: Option<&str>) -> String {
    format!("state = 'open'{}", and_in_scope("resource_ref", scope))
}

/// Open findings and analyzer findings by tier: known vulnerabilities, exposure (critical or high),
/// and everything else. An analyzer finding that is also an open finding counts once. Every row
/// carries the total of its tier.
pub(super) fn risk_tiers_sql(scope: Option<&str>) -> String {
    let open = open_findings_where(scope);
    let analyzer = analyzer_findings_where(scope);
    // fdai-ignore: fdai.rust.sql-format-string reason=only constants and predicates built from quoted literals are inserted
    format!(
        "WITH issues AS ( \
           SELECT rule_id, resource_ref, \
             CASE WHEN details->>'severity_rated' = 'false' THEN 'unrated' ELSE COALESCE(severity, 'medium') END AS severity, \
             COALESCE(NULLIF(details->>'observation', ''), NULLIF(details->>'summary', ''), NULLIF(details->>'title', ''), '') AS summary, \
             COALESCE(NULLIF(details->>'source_provider', ''), 'ontology_finding') AS source, \
             CASE WHEN jsonb_typeof(details->'cve_ids') = 'array' THEN COALESCE(details->'cve_ids'->>0, '') ELSE '' END AS cve, \
             detected_at \
           FROM ontology_finding WHERE {open} \
           UNION ALL \
           SELECT a.rule_id, a.resource_ref, a.severity, a.summary, 'analyzer_finding', '', a.updated_at \
           FROM (SELECT COALESCE(value->>'rule_id', value->'finding'->>'rule_id', '') AS rule_id, \
                        {ANALYZER_REF_SQL} AS resource_ref, \
                        COALESCE(value->>'severity', value->'finding'->>'severity', '') AS severity, \
                        COALESCE(NULLIF(value->>'summary', ''), NULLIF(value->>'observation', ''), NULLIF(value->>'message', ''), NULLIF(value->>'title', ''), NULLIF(value->'finding'->>'summary', ''), '') AS summary, \
                        updated_at \
                 FROM state_kv WHERE {analyzer}) a \
           WHERE NOT EXISTS (SELECT 1 FROM ontology_finding f WHERE f.state = 'open' \
                               AND f.rule_id = a.rule_id AND f.resource_ref = a.resource_ref) \
         ), tiers AS ( \
           SELECT *, CASE WHEN cve <> '' OR rule_id ILIKE 'defender.cve.%' OR rule_id ILIKE '%CVE-%' THEN 'cve' \
                          WHEN LOWER(severity) IN ('critical', 'high', 'error') THEN 'exposure' \
                          ELSE 'precheck' END AS tier \
           FROM issues \
         ), ranked AS ( \
           SELECT *, count(*) OVER (PARTITION BY tier) AS tier_total, \
                  row_number() OVER (PARTITION BY tier \
                    ORDER BY CASE LOWER(severity) WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'error' THEN 1 \
                                                  WHEN 'medium' THEN 2 ELSE 3 END, \
                             detected_at DESC, rule_id, resource_ref) AS rn \
           FROM tiers \
         ) \
         SELECT tier, rule_id, resource_ref, severity, summary, source, cve, tier_total \
         FROM ranked WHERE rn <= {LISTED_PER_TIER} ORDER BY tier, rn"
    )
}

/// CVE ids of the Defender for Cloud summary, and whether an open finding already covers each.
pub(super) const DEFENDER_CVES_SQL: &str = "\
    WITH named AS ( \
      SELECT DISTINCT UPPER(TRIM(cve)) AS cve \
      FROM state_kv, jsonb_array_elements_text( \
        CASE WHEN jsonb_typeof(value->'cves') = 'array' THEN value->'cves' ELSE '[]'::jsonb END) cve \
      WHERE key = 'runtime:cloud-defender-cves:v1' \
    ), covered AS ( \
      SELECT DISTINCT found[1] AS cve FROM ontology_finding f, \
        regexp_matches(UPPER(f.rule_id || ' ' || COALESCE(f.details->>'cve_ids', '')), 'CVE-[0-9]+-[0-9]+', 'g') found \
      WHERE f.state = 'open' \
    ) \
    SELECT cve, (cve IN (SELECT cve FROM covered))::text \
    FROM named WHERE cve ~ '^CVE-[0-9]+-[0-9]+$' ORDER BY cve LIMIT 5000";

/// The three lists of a report and their complete counts.
#[derive(Default)]
pub(super) struct ReportRisks {
    pub vulnerabilities: Vec<Value>,
    pub exposures: Vec<Value>,
    pub prechecks: Vec<Value>,
    pub vulnerability_total: u64,
    pub exposure_total: u64,
    pub precheck_total: u64,
    /// CVE ids in the Defender for Cloud summary. `None` when the report covers one subscription,
    /// because the summary does not name the subscription of a CVE.
    pub defender_cves: Option<u64>,
}

/// `code_cves` holds the upper-case CVE ids that the report counts as code issues.
pub(super) fn report_risks(
    tier_rows: &[Vec<Option<String>>],
    defender_rows: Option<&[Vec<Option<String>>]>,
    code_cves: &std::collections::BTreeSet<String>,
) -> ReportRisks {
    let mut risks = ReportRisks::default();
    for row in tier_rows {
        let (tier, rule_id) = (cell_str(row, 0), cell_str(row, 1));
        let (severity, source) = (cell_str(row, 3), cell_str(row, 5));
        let total = cell_i64(row, 7).unwrap_or(0).max(0) as u64;
        let resource = short_resource_name(&cell_str(row, 2));
        let summary = match cell_str(row, 4) {
            text if !text.trim().is_empty() => text,
            _ if !rule_id.is_empty() => humanize_rule_id_ko(&rule_id),
            _ => String::from("클라우드 보안 구성 점검 항목"),
        };
        if tier == "cve" {
            let cve_id = match cell_str(row, 6) {
                cve if !cve.trim().is_empty() => cve,
                _ => rule_id
                    .strip_prefix("defender.cve.")
                    .map(str::to_ascii_uppercase)
                    .unwrap_or(rule_id),
            };
            risks.vulnerability_total = total;
            risks.vulnerabilities.push(json!({
                "cve_id": cve_id, "severity": severity, "resource": resource,
                "summary": summary, "source": source,
            }));
            continue;
        }
        let (list, tier_total) = if tier == "exposure" {
            (&mut risks.exposures, &mut risks.exposure_total)
        } else {
            (&mut risks.prechecks, &mut risks.precheck_total)
        };
        *tier_total = total;
        list.push(json!({
            "rule_id": rule_id, "severity": severity, "resource": resource,
            "summary": summary, "source": source,
        }));
    }
    risks.defender_cves = defender_rows.map(|rows| rows.len() as u64);
    let mut listed = 0;
    for row in defender_rows.unwrap_or_default() {
        let cve = cell_str(row, 0);
        if cell_str(row, 1) == "true" || code_cves.contains(&cve) {
            continue;
        }
        risks.vulnerability_total += 1;
        listed += 1;
        if listed <= LISTED_DEFENDER_CVES {
            // The summary holds the ids alone, so neither the severity nor the resource is known.
            risks.vulnerabilities.push(json!({
                "cve_id": cve,
                "severity": "unrated",
                "resource": "Azure Defender for Cloud",
                "summary": format!("Defender for Cloud ARG securityresources에서 관측된 공식 취약점 ({cve})"),
                "source": "defender_for_cloud_securityresources",
            }));
        }
    }
    risks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::overview::subscription_scope_hash;
    use std::collections::BTreeSet;

    fn row(cells: &[&str]) -> Vec<Option<String>> {
        cells.iter().map(|cell| Some((*cell).to_string())).collect()
    }

    #[test]
    fn the_totals_come_from_the_query_and_an_unknown_severity_stays_unknown() {
        let tiers = [
            row(&["cve", "defender.cve.cve-2026-1", "s/vm-1", "unrated", "", "defender_for_cloud", "", "70"]),
            row(&["exposure", "object-storage.public", "s/st-1", "high", "Public", "ontology_finding", "", "312"]),
        ];
        let named = [
            row(&["CVE-2026-1", "true"]),
            row(&["CVE-2026-2", "false"]),
            row(&["CVE-2026-3", "false"]),
        ];
        let code_cves = BTreeSet::from([String::from("CVE-2026-3")]);
        let risks = report_risks(&tiers, Some(&named), &code_cves);
        // CVE-2026-1 is an open finding and CVE-2026-3 a code issue, so only CVE-2026-2 adds one.
        assert_eq!((risks.vulnerability_total, risks.exposure_total, risks.precheck_total), (71, 312, 0));
        assert_eq!(risks.vulnerabilities.len(), 2);
        assert_eq!(risks.vulnerabilities[0]["cve_id"], "CVE-2026-1");
        assert_eq!(risks.vulnerabilities[1]["severity"], "unrated");
        assert_eq!(risks.defender_cves, Some(3));

        let one_subscription = report_risks(&tiers, None, &code_cves);
        assert_eq!(one_subscription.vulnerability_total, 70);
        assert_eq!(one_subscription.defender_cves, None);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_report_of_one_subscription_holds_its_rows_only() {
        let mine = "11111111-2222-3333-4444-555555555555";
        let my_scope = subscription_scope_hash(mine);
        let graph = crate::repos::test_graph::TestGraph::create("report_scope", &[], &[]).await;
        graph
            .run(&format!(
                "ALTER TABLE ontology_finding ADD COLUMN details jsonb; \
                 CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) \
                   SELECT 'object-storage.public', scope || '/storage/a' || i, 'high', 'open', now(), '{{}}'::jsonb \
                     FROM generate_series(1, 65) i, (VALUES ('{my_scope}'), ('scope-other')) s(scope); \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) VALUES \
                   ('defender.assessment.z', '{my_scope}/vm/1', 'medium', 'open', now(), \
                    '{{\"severity_rated\": false, \"cve_ids\": [\"CVE-2026-10\"]}}'), \
                   ('object-storage.public', '{my_scope}/storage/gone', 'high', 'resolved', now(), '{{}}'); \
                 INSERT INTO state_kv (key, value) VALUES \
                   ('runtime:analyzer-finding-current:1', '{{\"rule_id\": \"object-storage.public\", \"resource_ref\": \"{my_scope}/storage/a1\", \"severity\": \"high\"}}'), \
                   ('runtime:analyzer-finding-current:2', '{{\"rule_id\": \"vm.cpu\", \"resource_ref\": \"/subscriptions/{mine}/resourceGroups/rg/vm\", \"severity\": \"low\"}}'), \
                   ('runtime:analyzer-finding-current:3', '{{\"rule_id\": \"vm.cpu\", \"resource_ref\": \"scope-other/vm\", \"severity\": \"low\"}}'), \
                   ('runtime:cloud-defender-cves:v1', '{{\"cves\": [\"CVE-2026-1\", \"cve-2026-10\"]}}')"
            ))
            .await;
        let read = |sql: String| {
            let db = graph.db.clone();
            async move { db.query_single_readonly(&sql).await.map(|result| result.rows) }
        };
        let one = read(risk_tiers_sql(Some(mine))).await;
        let all = read(risk_tiers_sql(None)).await;
        let analyzer = read(format!(
            "SELECT count(*) FROM state_kv WHERE {}",
            analyzer_findings_where(Some(mine))
        ))
        .await;
        let defender = read(DEFENDER_CVES_SQL.to_string()).await;
        graph.remove().await;

        let one = report_risks(&one.expect("one"), None, &BTreeSet::new());
        // The analyzer finding on a1 is the same issue as its open finding.
        assert_eq!((one.vulnerability_total, one.exposure_total, one.precheck_total), (1, 65, 1));
        assert_eq!(one.exposures.len(), LISTED_PER_TIER);
        assert_eq!(one.vulnerabilities[0]["severity"], "unrated");
        let all = report_risks(&all.expect("all"), Some(&defender.expect("cves")), &BTreeSet::new());
        assert_eq!((all.vulnerability_total, all.exposure_total, all.precheck_total), (2, 130, 2));
        assert_eq!(cell_i64(&analyzer.expect("analyzer")[0], 0), Some(2));
    }
}
