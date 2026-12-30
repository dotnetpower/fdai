// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CVEs that Defender for Cloud reports: the resource that owns them, and whether it still exists.

use super::delta_changes::CloudPostureFindingRecord;
use super::*;

/// The ARM resource that owns what Defender for Cloud names. Defender reports a container image under
/// a path inside its registry and a container as `<app>___<container>`; the inventory holds neither.
pub(super) fn owning_arm_id(target: &str) -> &str {
    let lower = target.to_ascii_lowercase();
    let end = lower
        .find("/securityentitydata/")
        .or_else(|| lower.find("/microsoft.app/containerapps/").and_then(|_| lower.find("___")));
    &target[..end.unwrap_or(target.len())]
}

pub(super) fn severity_rank(severity: &str) -> u8 {
    match severity {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

pub(super) fn extract_cve_ids_from_text(raw: &str) -> Vec<String> {
    let upper = raw.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut i = 0usize;
    while i + 9 <= bytes.len() {
        if &bytes[i..i + 4] == b"CVE-" {
            let mut j = i + 4;
            let year_start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() && j - year_start < 4 {
                j += 1;
            }
            if j - year_start == 4 && j < bytes.len() && bytes[j] == b'-' {
                j += 1;
                let num_start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() && j - num_start < 7 {
                    j += 1;
                }
                if j - num_start >= 4 {
                    out.insert(upper[i..j].to_string());
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.into_iter().collect()
}

/// Corrects the CVE list of open findings, because a package keeps its finding while Defender for
/// Cloud adds and removes CVEs.
pub(super) async fn correct_cve_ids(client: &mut PgWireClient, findings: &[CloudPostureFindingRecord]) {
    let current: Vec<String> = findings
        .iter()
        .filter(|finding| !finding.cve_ids.is_empty())
        .map(|finding| {
            format!(
                "({}, {}, {}::jsonb)",
                pg_quote_literal(&finding.rule_id),
                pg_quote_literal(&finding.resource_ref),
                pg_quote_literal(&json!(finding.cve_ids).to_string())
            )
        })
        .collect();
    if current.is_empty() {
        return;
    }
    let sql = format!(
        "UPDATE ontology_finding f \
         SET details = f.details || jsonb_build_object('cve_ids', c.cve_ids) \
         FROM (VALUES {}) AS c(rule_id, resource_ref, cve_ids) \
         WHERE f.rule_id = c.rule_id AND f.resource_ref = c.resource_ref AND f.state = 'open' \
           AND f.details->>'source_provider' = 'defender_for_cloud' \
           AND f.details->'cve_ids' IS DISTINCT FROM c.cve_ids",
        current.join(", ")
    );
    if client.simple_query(&sql).await.is_err() {
        eprintln!("defender_cve_list_correction_failed");
    }
}

/// CVEs on a resource of the inventory. Defender for Cloud keeps reporting a deleted resource for a
/// while, so the others are not a vulnerability of this environment. `None` means that the inventory
/// could not be read.
pub(super) async fn confirmed_cves(
    client: &mut PgWireClient,
    findings: &[CloudPostureFindingRecord],
) -> Option<BTreeSet<String>> {
    let refs: BTreeSet<&str> = findings
        .iter()
        .filter(|finding| !finding.cve_ids.is_empty())
        .map(|finding| finding.resource_ref.as_str())
        .collect();
    if refs.is_empty() {
        return Some(BTreeSet::new());
    }
    let list = refs.into_iter().map(pg_quote_literal).collect::<Vec<_>>().join(", ");
    let sql = format!("SELECT id FROM ontology_resource WHERE id IN ({list})");
    let Ok(result) = client.simple_query(&sql).await else {
        eprintln!("defender_cve_resource_lookup_failed");
        return None;
    };
    let known: BTreeSet<&str> =
        result.rows.iter().filter_map(|row| row.first()?.as_deref()).collect();
    Some(
        findings
            .iter()
            .filter(|finding| known.contains(finding.resource_ref.as_str()))
            .flat_map(|finding| finding.cve_ids.iter().cloned())
            .collect(),
    )
}

/// Resources that one unconfirmed CVE names.
const MAX_NAMED: usize = 20;
/// The list is one stored value, and a tenant can have thousands of deleted images.
const MAX_UNCONFIRMED: usize = 2_000;

/// What Defender for Cloud named with each CVE that belongs to no resource of the inventory, the worst
/// first. Without this only a number of such CVEs would be left.
pub(super) fn describe_unconfirmed(cves: &[&String], findings: &[CloudPostureFindingRecord]) -> Vec<Value> {
    let mut named: BTreeMap<&str, Vec<&CloudPostureFindingRecord>> = BTreeMap::new();
    for finding in findings {
        for cve in &finding.cve_ids {
            named.entry(cve).or_default().push(finding);
        }
    }
    let mut rows: Vec<(u8, Value)> = cves
        .iter()
        .map(|cve| {
            let on = named.get(cve.as_str()).map_or(&[][..], Vec::as_slice);
            let worst = on.iter().map(|finding| finding.severity.as_str()).min_by_key(|word| severity_rank(word));
            let refs: BTreeSet<&str> = on.iter().map(|finding| finding.resource_ref.as_str()).collect();
            let resources: Vec<Value> = refs
                .iter()
                .take(MAX_NAMED)
                .map(|id| json!({ "id": id, "name": id.rsplit('/').next().unwrap_or(id) }))
                .collect();
            let row = json!({ "cve": cve, "severity": worst, "resource_count": refs.len(), "resources": resources });
            (worst.map_or(4, severity_rank), row)
        })
        .collect();
    rows.sort_by_key(|(rank, _)| *rank);
    rows.into_iter().take(MAX_UNCONFIRMED).map(|(_, row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::super::{delta_changes::parse_defender_and_policy_findings, to_neutral_id};
    use super::*;

    #[test]
    fn a_container_image_belongs_to_its_registry_and_keeps_every_cve() {
        const GROUP: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers";
        let row = |id: String, severity: &str, cves: &[&str]| {
            json!({ "properties": {
                "displayName": "Update glibc",
                "status": { "code": "Unhealthy", "severity": severity },
                "resourceDetails": { "Id": id },
                "additionalData": { "CvesDetails": json!(cves).to_string() }
            }})
        };
        let registry = format!("{GROUP}/Microsoft.ContainerRegistry/registries/acr01");
        let app = format!("{GROUP}/Microsoft.App/containerApps/ca-db");
        let many: Vec<String> = (0..20).map(|n| format!("CVE-2026-20{n:02}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let rows = [
            row(format!("{registry}/securityEntityData/repositories-a-images-sha256:1"), "Low", &["CVE-2026-1001"]),
            row(format!("{registry}/securityEntityData/repositories-b-images-sha256:2"), "High", &["CVE-2026-1001", "CVE-2026-1002"]),
            row(format!("{app}___ca-db"), "Medium", &many),
        ];
        let (findings, cves) = parse_defender_and_policy_findings(&rows, &[]);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].resource_ref, to_neutral_id(&registry));
        assert_eq!(findings[0].cve_ids, ["CVE-2026-1001", "CVE-2026-1002"]);
        assert_eq!(findings[0].severity, "high");
        assert_eq!(findings[1].resource_ref, to_neutral_id(&app));
        assert_eq!(findings[1].cve_ids.len(), 20);
        assert_eq!(cves.len(), 22);
        let gone = [String::from("CVE-2026-2000"), String::from("CVE-2026-1002"), String::from("CVE-2026-9999")];
        let gone = describe_unconfirmed(&gone.iter().collect::<Vec<_>>(), &findings);
        assert_eq!((&gone[0]["cve"], &gone[0]["severity"]), (&json!("CVE-2026-1002"), &json!("high")));
        assert_eq!(gone[0]["resources"][0]["name"], json!("acr01"));
        assert_eq!(gone[2]["resource_count"], json!(0), "a CVE that names no resource stays in the list");
        // Three underscores mean a container only below a container app.
        assert_eq!(owning_arm_id("/subscriptions/s/x/a___b"), "/subscriptions/s/x/a___b");
    }
}
