//! What a stored finding or evaluation really says, for rules and CVEs the catalog cannot describe:
//! findings of external scanners, undecided evaluations and modes the edition cannot apply.

use super::catalog_documents::BaselineRuleOutcome;
use super::*;

const MAX_FINDING_RESOURCES: usize = 25;

/// Violations of the latest evaluation, or `None` when it decided nothing (only abstained).
pub(super) fn decided_violations(violated: i64, compliant: i64) -> Option<i64> {
    (violated > 0 || compliant > 0).then_some(violated)
}

pub(super) fn outcome_violations(outcome: Option<&BaselineRuleOutcome>) -> Value {
    outcome
        .and_then(|o| decided_violations(o.violated, o.compliant))
        .map_or(Value::Null, |n| json!(n))
}

/// Whether a rule list asks only for rules that found a violation.
pub(super) fn wants_detected(activation_state: Option<&str>) -> bool {
    clean_opt(activation_state)
        .is_some_and(|state| state.split('|').any(|part| part.trim().eq_ignore_ascii_case("detected")))
}

/// Whether the latest evaluation of a rule that runs found a violation. A rule that is off or lacks
/// its input is not evaluated now, so an older result does not count.
pub(super) fn catalog_rule_detected(
    entry: &CachedRuleDetail,
    enabled: bool,
    outcomes: &HashMap<String, BaselineRuleOutcome>,
) -> bool {
    enabled
        && !entry.input_not_collected()
        && outcomes.get(&entry.rule_id).is_some_and(|o| o.violated > 0)
}

pub(super) fn shield_rule_detected(outcome: Option<&SubscriptionShieldLiveRuleOutcome>) -> bool {
    outcome.is_some_and(|o| o.evaluated && o.violated > 0)
}

/// Puts the most severe rules first, and those with more violations first within a severity.
pub(super) fn sort_by_severity_and_violations(rules: &mut [Value]) {
    rules.sort_by_key(|rule| {
        let severity = rule.get("severity").and_then(Value::as_str).unwrap_or("");
        let rank = ["critical", "high", "medium", "low"]
            .iter()
            .position(|known| severity.eq_ignore_ascii_case(known))
            .unwrap_or(4);
        let violated = rule
            .pointer("/baseline_outcomes/violated")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        (rank, std::cmp::Reverse(violated))
    });
}

/// Remediation deadline that belongs to a priority tier, so a row never shows P1 next to 14 days.
pub(super) fn deadline_for_priority(tier: &str) -> Option<(&'static str, &'static str)> {
    match tier {
        "P0" => Some(("immediate_24h", "24시간 긴급 조치")),
        "P1" => Some(("urgent_72h", "72시간 우선 조치")),
        "P2" => Some(("high_14d", "14일 이내 조치")),
        "P3" => Some(("standard_30d", "30일 표준 조치")),
        _ => None,
    }
}

/// A CVSS score of zero in a feed means the score is missing.
pub(super) fn known_cvss(score: f64) -> Value {
    if score > 0.0 {
        json!(score)
    } else {
        Value::Null
    }
}

/// An observe-only edition never applies a rule: every enabled rule is in shadow mode. Translates a
/// rule list filter into the states the catalog stores.
#[must_use]
pub fn observe_only_activation_filter(mode: &str) -> Option<&'static str> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "shadow" => Some("enabled"),
        // Both at once match no rule.
        "enforce" => Some("enabled|disabled"),
        _ => None,
    }
}

/// Shows the mode an observe-only edition really runs its rules in.
pub fn apply_observe_only_modes(payload: &mut Value) {
    let relabel = |rule: &mut Value| {
        if rule.get("mode").and_then(Value::as_str) == Some("Enforce") {
            rule["mode"] = json!("Shadow");
        }
    };
    for key in ["rules", "items"] {
        if let Some(rows) = payload.get_mut(key).and_then(Value::as_array_mut) {
            rows.iter_mut().for_each(relabel);
        }
    }
    if let Some(rule) = payload.get_mut("rule").filter(|r| r.is_object()) {
        relabel(rule);
    }
}

fn provider_label(rule_id: &str, provider: &str) -> &'static str {
    match provider {
        "azure_policy" => "Azure Policy",
        "defender_for_cloud" => "Defender for Cloud",
        _ if rule_id.starts_with("azure-policy.") => "Azure Policy",
        _ if rule_id.starts_with("defender.") => "Defender for Cloud",
        _ => "FDAI",
    }
}

/// Findings of one rule that is not in the rule catalog, described from the findings themselves.
pub(super) async fn uncatalogued_finding(db: &DbHandle, rule_id: &str) -> Option<Value> {
    let lit = pg_quote_literal(rule_id);
    let sql = format!(
        "SELECT f.resource_ref, r.object_type, COALESCE(r.properties->>'name', ''), \
                f.severity, f.state, COALESCE(f.details->>'observation', ''), \
                COALESCE(f.details->>'source_provider', ''), \
                to_char(f.detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                count(*) FILTER (WHERE f.state = 'open') OVER (), \
                count(*) FILTER (WHERE f.state <> 'open') OVER () \
         FROM ontology_finding f LEFT JOIN ontology_resource r ON r.id = f.resource_ref \
         WHERE f.rule_id IN ({lit}, 'rule:' || {lit}) \
         ORDER BY (f.state = 'open') DESC, f.detected_at DESC LIMIT {MAX_FINDING_RESOURCES}"
    );
    let rows = db.query_single_readonly(&sql).await.ok()?.rows;
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| (0..10).map(|i| cell_str(row, i)).collect())
        .collect();
    let policy_name = match rule_id
        .strip_prefix("azure-policy.")
        .filter(|id| is_uuid_like(id))
    {
        Some(guid) if !cells.is_empty() => azure_policy_name(db, guid).await,
        _ => None,
    };
    describe_uncatalogued_finding(rule_id, &cells, policy_name.as_deref())
}

async fn azure_policy_name(db: &DbHandle, guid: &str) -> Option<String> {
    let sql = format!(
        "SELECT d.value->'parameters'->>'azure_policy_display_name' \
         FROM state_kv kv, jsonb_each(kv.value->'details') d \
         WHERE kv.key = 'operator-projection:workflow:rule.list' \
           AND lower(d.value->'parameters'->>'azure_policy_name') = {} LIMIT 1",
        pg_quote_literal(&guid.to_ascii_lowercase())
    );
    let res = db.query_single_readonly(&sql).await.ok()?;
    let name = res.rows.first().map(|row| cell_str(row, 0))?;
    (!name.trim().is_empty()).then_some(name)
}

fn describe_uncatalogued_finding(
    rule_id: &str,
    rows: &[Vec<String>],
    policy_name: Option<&str>,
) -> Option<Value> {
    let newest = rows.first()?;
    let count = |i: usize| newest[i].parse::<u64>().unwrap_or(0);
    let (open, closed) = (count(8), count(9));
    let title = policy_name.map_or_else(
        || {
            let observed = newest[5].trim();
            let bare = observed
                .strip_prefix("Azure Policy NonCompliant: ")
                .unwrap_or(observed);
            if bare.is_empty() {
                rule_id.to_string()
            } else {
                bare.to_string()
            }
        },
        str::to_string,
    );
    let resources: Vec<Value> = rows
        .iter()
        .filter(|row| row[4] == "open")
        .map(|row| {
            let name = if row[2].trim().is_empty() {
                row[0].rsplit('/').next().unwrap_or(&row[0]).to_string()
            } else {
                row[2].clone()
            };
            json!({
                "resource_id": row[0],
                "name": name,
                "resource_type": row[1],
                "resource_group": extract_resource_group_from_id(&row[0], &json!({})),
                "verdict": "violated",
                "detected_at": row[7],
                "ontology_link": format!("/governance/ontology?item={}", encode_query_component(&row[0]))
            })
        })
        .collect();
    let shown = resources.len() as u64;
    Some(json!({
        "rule_id": rule_id,
        "in_catalog": false,
        "title": title,
        "source": provider_label(rule_id, &newest[6]),
        "severity": newest[3],
        "open_count": open,
        "closed_count": closed,
        "last_detected_at": newest[7],
        "observation_evidence": {
            "observability_tier": "auto_observed",
            "observed_by_agent": "fdai.pantheon.huginn",
            "last_checked_at": newest[7],
            "summary": { "matched_total": open, "violated_count": open },
            "matched_resources": resources,
            "truncated": open > shown,
            "execution_authority": false
        }
    }))
}

/// Title, severity and affected resources Defender for Cloud reported, by CVE id.
pub(super) async fn load_defender_cve_findings(db: &DbHandle) -> Map<String, Value> {
    let sql = "SELECT upper(c.cve), \
                      COALESCE(max(f.details->>'observation'), ''), \
                      CASE min(CASE f.severity WHEN 'critical' THEN 0 WHEN 'high' THEN 1 \
                                               WHEN 'medium' THEN 2 ELSE 3 END) \
                        WHEN 0 THEN 'critical' WHEN 1 THEN 'high' WHEN 2 THEN 'medium' ELSE 'low' END, \
                      count(DISTINCT f.resource_ref), \
                      COALESCE(min(COALESCE(NULLIF(r.properties->>'name', ''), f.resource_ref)), '') \
               FROM ontology_finding f \
               CROSS JOIN LATERAL jsonb_array_elements_text( \
                 CASE jsonb_typeof(f.details->'cve_ids') WHEN 'array' THEN f.details->'cve_ids' \
                      ELSE '[]'::jsonb END) AS c(cve) \
               LEFT JOIN ontology_resource r ON r.id = f.resource_ref \
               WHERE f.state = 'open' AND f.rule_id LIKE 'defender.cve.%' \
               GROUP BY 1 LIMIT 5000";
    let Ok(res) = db.query_single_readonly(sql).await else {
        return Map::new();
    };
    res.rows
        .iter()
        .map(|row| {
            (
                cell_str(row, 0),
                json!({
                    "title": cell_str(row, 1),
                    "severity": cell_str(row, 2),
                    "resource_count": cell_i64(row, 3).unwrap_or(0),
                    "resource": cell_str(row, 4),
                }),
            )
        })
        .collect()
}

/// Display values of a CVE only Defender for Cloud reported. Unknown values stay unknown.
pub(super) struct DefenderCve {
    pub title_ko: String,
    pub title_en: String,
    pub severity: String,
    pub target: String,
}

pub(super) fn describe_defender_cve(cve_id: &str, finding: Option<&Value>) -> DefenderCve {
    let text = |key: &str| {
        finding
            .and_then(|f| f.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
    };
    let count = finding
        .and_then(|f| f.get("resource_count"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let title = text("title");
    let named = !title.is_empty() && !title.eq_ignore_ascii_case(cve_id);
    let resource = text("resource").rsplit('/').next().unwrap_or("");
    DefenderCve {
        title_ko: if named {
            title.to_string()
        } else {
            String::from("Defender for Cloud가 탐지한 취약점 (이름 미측정)")
        },
        title_en: if named {
            title.to_string()
        } else {
            String::from("Vulnerability found by Defender for Cloud (name not measured)")
        },
        severity: match text("severity") {
            "" => String::from("undetermined"),
            known => known.to_string(),
        },
        target: match count {
            0 => String::from("대상 리소스 미측정"),
            1 => resource.to_string(),
            n => format!("{resource} 외 {}개", n - 1),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_detected_filter_is_read_alone_or_joined_with_a_mode() {
        for asked in ["detected", " Detected ", "detected|mode:enforce"] {
            assert!(wants_detected(Some(asked)), "{asked}");
        }
        for other in [None, Some(""), Some("all"), Some("enabled|mode:enforce"), Some("undetected")] {
            assert!(!wants_detected(other), "{other:?}");
        }
    }

    #[test]
    fn a_shield_rule_is_detected_only_by_a_judged_violation() {
        let outcome = |evaluated, violated| SubscriptionShieldLiveRuleOutcome {
            evaluated,
            violated,
            ..Default::default()
        };
        assert!(shield_rule_detected(Some(&outcome(true, 1))));
        assert!(!shield_rule_detected(Some(&outcome(true, 0))));
        assert!(!shield_rule_detected(Some(&outcome(false, 3))));
        assert!(!shield_rule_detected(None));
    }

    #[test]
    fn detected_rules_start_with_the_most_severe_and_most_violated() {
        let rule = |id: &str, severity: &str, violated: i64| {
            json!({ "id": id, "severity": severity, "baseline_outcomes": { "violated": violated } })
        };
        let mut rules = vec![
            rule("low", "low", 99),
            rule("high-1", "High", 1),
            rule("high-7", "high", 7),
            rule("critical", "critical", 1),
            json!({ "id": "unknown" }),
        ];
        sort_by_severity_and_violations(&mut rules);
        let ids: Vec<_> = rules.iter().filter_map(|r| r["id"].as_str()).collect();
        assert_eq!(ids, ["critical", "high-7", "high-1", "low", "unknown"]);
    }

    fn row(resource: &str, name: &str, state: &str, observation: &str) -> Vec<String> {
        [
            resource,
            "storage-account",
            name,
            "high",
            state,
            observation,
            "azure_policy",
            "2026-12-24T00:00:00Z",
            "2",
            "1",
        ]
        .map(str::to_string)
        .to_vec()
    }

    #[test]
    fn an_uncatalogued_rule_is_described_from_its_findings() {
        let rows = vec![
            row(
                "sub/rg/stg1",
                "stg1",
                "open",
                "Azure Policy NonCompliant: Deny public blob",
            ),
            row("sub/rg/stg2", "", "open", ""),
            row("sub/rg/stg3", "", "resolved", ""),
        ];
        let got = describe_uncatalogued_finding("azure-policy.deny-public-blob", &rows, None)
            .unwrap_or(Value::Null);
        assert_eq!(got["title"], "Deny public blob");
        assert_eq!(got["in_catalog"], false);
        assert_eq!(got["source"], "Azure Policy");
        assert_eq!(
            (got["open_count"].as_u64(), got["closed_count"].as_u64()),
            (Some(2), Some(1))
        );
        let shown = &got["observation_evidence"]["matched_resources"];
        assert_eq!(shown.as_array().map(Vec::len), Some(2));
        assert_eq!(shown[1]["name"], "stg2");
        let named = describe_uncatalogued_finding("azure-policy.x", &rows, Some("Named policy"));
        assert_eq!(named.unwrap_or(Value::Null)["title"], "Named policy");
        assert!(describe_uncatalogued_finding("azure-policy.none", &[], None).is_none());
    }

    #[test]
    fn an_undecided_evaluation_is_not_zero_violations() {
        assert_eq!(decided_violations(0, 0), None);
        assert_eq!(decided_violations(0, 3), Some(0));
        assert_eq!(decided_violations(2, 0), Some(2));
        assert_eq!(outcome_violations(None), Value::Null);
    }

    #[test]
    fn an_observe_only_edition_shows_and_filters_shadow_mode() {
        let mut payload = json!({
            "rules": [{ "id": "a", "mode": "Enforce" }, { "id": "b", "mode": "Disabled" }],
            "rule": { "mode": "Enforce" }
        });
        apply_observe_only_modes(&mut payload);
        assert_eq!(payload["rules"][0]["mode"], "Shadow");
        assert_eq!(payload["rules"][1]["mode"], "Disabled");
        assert_eq!(payload["rule"]["mode"], "Shadow");
        assert_eq!(observe_only_activation_filter("Shadow"), Some("enabled"));
        assert_eq!(
            observe_only_activation_filter("enforce"),
            Some("enabled|disabled")
        );
        assert_eq!(observe_only_activation_filter("disabled"), None);
    }

    #[test]
    fn a_defender_cve_shows_what_defender_reported_and_nothing_else() {
        let finding = json!({ "title": "OpenSSL overflow", "severity": "medium", "resource_count": 3, "resource": "sub/rg/vm1" });
        let known = describe_defender_cve("CVE-2026-1", Some(&finding));
        assert_eq!(
            (known.title_ko.as_str(), known.severity.as_str()),
            ("OpenSSL overflow", "medium")
        );
        assert_eq!(known.target, "vm1 외 2개");
        let unknown = describe_defender_cve("CVE-2026-1", None);
        assert_eq!(unknown.severity, "undetermined");
        assert!(!unknown.title_ko.contains("CVE-2026-1"));
        assert_eq!(known_cvss(0.0), Value::Null);
        assert_eq!(deadline_for_priority("P1").map(|d| d.0), Some("urgent_72h"));
    }
}
