// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CycloneDX 1.5 SBOM Generator & License Policy Evaluator (`sbom.rs`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::lockfiles::LockedDependency;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SbomComponent {
    pub purl: String,
    pub name: String,
    pub version: String,
    pub ecosystem: String,
    pub license_spdx: String,
    #[serde(default)]
    pub license_category: String,
    pub license_forbidden: bool,
    pub direct: bool,
    pub vex_status: String,
    pub vulnerability_ids: Vec<String>,
    pub lockfile_path: String,
}

/// Classifies an SPDX license expression into enterprise legal categories:
/// `Permissive`, `WeakCopyleft`, `StrongCopyleft`, `Proprietary`, or `Unknown`.
#[must_use]
pub fn classify_license_category(license_spdx: &str) -> &'static str {
    let up = license_spdx.trim().to_ascii_uppercase();
    if up.is_empty() || up == "UNKNOWN" || up == "NOASSERTION" {
        return "Unknown";
    }
    if up.contains("AGPL") || (up.contains("GPL-") && !up.contains("LGPL") && !up.contains("WITH CLASSPATH") && !up.contains("WITH GCC")) || up.contains("SSPL") {
        return "StrongCopyleft";
    }
    if up.contains("LGPL") || up.contains("MPL-") || up.contains("EPL-") || up.contains("CDDL") || up.contains("EUPL") {
        return "WeakCopyleft";
    }
    if up.contains("MIT")
        || up.contains("APACHE")
        || up.contains("BSD")
        || up.contains("ISC")
        || up.contains("ZLIB")
        || up.contains("CC0")
        || up.contains("UNLICENSE")
        || up.contains("BSL-1.0")
        || up.contains("UNICODE")
        || up.contains("0BSD")
    {
        return "Permissive";
    }
    if up.contains("PROPRIETARY") || up.contains("COMMERCIAL") {
        return "Proprietary";
    }
    "Unknown"
}

fn single_spdx_token_forbidden(token: &str, forbidden_upper: &[String]) -> bool {
    let clean_full = token.trim().trim_matches(|c| c == '(' || c == ')').trim();
    if clean_full.is_empty() || clean_full == "UNKNOWN" {
        return false;
    }
    // Honor SPDX `WITH` exception expressions (e.g. `Apache-2.0 WITH LLVM-exception`,
    // `GPL-2.0-only WITH Classpath-exception-2.0` -> base license evaluated cleanly).
    let base_lic = clean_full
        .split_once(" WITH ")
        .map_or(clean_full, |(lhs, _)| lhs.trim());
    let has_permissive_exception = clean_full.contains(" WITH CLASSPATH-EXCEPTION")
        || clean_full.contains(" WITH AUTOCONF-EXCEPTION")
        || clean_full.contains(" WITH GCC-EXCEPTION");
    if has_permissive_exception && base_lic.starts_with("GPL-2.0") {
        return false;
    }
    forbidden_upper.iter().any(|fu| {
        base_lic == fu
            || base_lic.starts_with(&format!("{fu}-"))
            || base_lic.starts_with(&format!("{fu}+"))
            || base_lic.starts_with(&format!("{fu} "))
    })
}

const MAX_SPDX_DEPTH: usize = 32;

/// Finds top-level binary operator (`" OR "` or `" AND "`) at parenthesis depth 0 and returns all split slices.
fn split_spdx_top_level<'a>(expr: &'a str, op: &str) -> Vec<&'a str> {
    let bytes = expr.as_bytes();
    let op_bytes = op.as_bytes();
    let mut parts = Vec::new();
    let mut depth: i32 = 0;
    let mut start = 0_usize;
    let mut i = 0_usize;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth = (depth - 1).max(0),
            _ if depth == 0 && bytes[i..].starts_with(op_bytes) => {
                parts.push(expr[start..i].trim());
                i += op_bytes.len();
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(expr[start..].trim());
    parts
}

fn strip_outer_matching_parens_bounded(expr: &str) -> Result<&str, ()> {
    let mut s = expr.trim();
    let mut stripped: usize = 0;
    loop {
        if !(s.starts_with('(') && s.ends_with(')')) {
            return Ok(s);
        }
        let mut depth: i32 = 0;
        let mut wraps_whole = true;
        for (idx, b) in s.bytes().enumerate() {
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth -= 1;
                if depth == 0 && idx + 1 < s.len() {
                    wraps_whole = false;
                    break;
                }
            }
        }
        if wraps_whole && depth == 0 {
            stripped += 1;
            if stripped > MAX_SPDX_DEPTH {
                return Err(());
            }
            s = s[1..s.len() - 1].trim();
        } else {
            return Ok(s);
        }
    }
}

/// Recursive SPDX boolean evaluator honoring strict precedence `()` > `AND` > `OR` with
/// fail-closed nesting depth cap (`depth > MAX_SPDX_DEPTH => true`).
fn eval_spdx_expr_forbidden(expr: &str, forbidden_upper: &[String], depth: usize) -> bool {
    if depth > MAX_SPDX_DEPTH {
        return true;
    }
    let Ok(clean) = strip_outer_matching_parens_bounded(expr) else {
        return true;
    };
    if clean.is_empty() || clean == "UNKNOWN" {
        return false;
    }
    // Lowest precedence: `OR` — allowed if ANY branch is allowed (forbidden iff ALL branches forbidden).
    let or_parts = split_spdx_top_level(clean, " OR ");
    if or_parts.len() > 1 {
        return or_parts
            .iter()
            .all(|part| eval_spdx_expr_forbidden(part, forbidden_upper, depth + 1));
    }
    // Higher precedence: `AND` — forbidden if ANY required conjunct is forbidden.
    let and_parts = split_spdx_top_level(clean, " AND ");
    if and_parts.len() > 1 {
        return and_parts
            .iter()
            .any(|part| eval_spdx_expr_forbidden(part, forbidden_upper, depth + 1));
    }
    single_spdx_token_forbidden(clean, forbidden_upper)
}

/// Evaluates an SPDX license expression against `forbidden_licenses` with proper parenthesized
/// precedence (`()` > `AND` > `OR`) so `(MIT OR Apache-2.0) AND AGPL-3.0` is strictly blocked.
#[must_use]
pub fn is_license_forbidden(license_spdx: &str, forbidden_licenses: &[String]) -> bool {
    let spaced = license_spdx
        .trim()
        .to_ascii_uppercase()
        .replace('(', " ( ")
        .replace(')', " ) ");
    let normalized = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() || normalized == "UNKNOWN" {
        return false;
    }
    let forbidden_upper: Vec<String> = forbidden_licenses
        .iter()
        .map(|f| f.trim().to_ascii_uppercase())
        .filter(|f| !f.is_empty())
        .collect();
    if forbidden_upper.is_empty() {
        return false;
    }
    eval_spdx_expr_forbidden(&normalized, &forbidden_upper, 0)
}

/// Builds deduplicated SBOM components enriched with VEX status and license verdict.
#[must_use]
pub fn build_sbom_components(
    deps: &[LockedDependency],
    vulns_by_purl: &BTreeMap<String, Vec<String>>,
    forbidden_licenses: &[String],
) -> Vec<SbomComponent> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out: Vec<SbomComponent> = Vec::new();

    for dep in deps.iter().take(MAX_SBOM_COMPONENTS) {
        let clean_purl = sanitize_sbom_text(&dep.purl);
        if !seen.insert(clean_purl.clone()) {
            continue;
        }
        let vuln_ids = vulns_by_purl.get(&dep.purl).cloned().unwrap_or_default();
        let vex_status = if vuln_ids.is_empty() {
            String::from("not_affected")
        } else {
            String::from("affected")
        };
        let forbidden = is_license_forbidden(&dep.license_spdx, forbidden_licenses);
        let license_category = classify_license_category(&dep.license_spdx).to_string();
        out.push(SbomComponent {
            purl: clean_purl,
            name: sanitize_sbom_text(&dep.name),
            version: sanitize_sbom_text(&dep.version),
            ecosystem: dep.ecosystem.display_label().to_string(),
            license_spdx: sanitize_sbom_text(&dep.license_spdx),
            license_category,
            license_forbidden: forbidden,
            direct: dep.direct,
            vex_status,
            vulnerability_ids: vuln_ids,
            lockfile_path: sanitize_sbom_text(&dep.lockfile_path),
        });
    }

    // Prioritize affected components first, then known SPDX licenses, then direct deps, then ecosystem balance.
    out.sort_by(|a, b| {
        let va = u8::from(a.vulnerability_ids.is_empty());
        let vb = u8::from(b.vulnerability_ids.is_empty());
        let la = u8::from(a.license_spdx == "UNKNOWN" || a.license_spdx.is_empty());
        let lb = u8::from(b.license_spdx == "UNKNOWN" || b.license_spdx.is_empty());
        let da = u8::from(!a.direct);
        let db = u8::from(!b.direct);
        va.cmp(&vb)
            .then_with(|| la.cmp(&lb))
            .then_with(|| da.cmp(&db))
            .then_with(|| a.ecosystem.cmp(&b.ecosystem))
            .then_with(|| a.name.cmp(&b.name))
    });

    out
}

/// Pure-Rust zero-dependency Unix epoch seconds -> RFC 3339 UTC timestamp (`YYYY-MM-DDTHH:MM:SSZ`)
/// using Howard Hinnant's exact civil-from-days algorithm.
#[must_use]
pub fn unix_s_to_rfc3339(ts_s: u64) -> String {
    let days = (ts_s / 86_400) as i64;
    let rem = ts_s % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Serializes components into standards-compliant CycloneDX 1.5 JSON with VEX `vulnerabilities[]`
/// and CISA/NTIA SBOM Minimum Elements (`serialNumber`, `metadata.timestamp`, `supplier`, `dependencies`).
#[must_use]
pub fn to_cyclonedx_1_5(repo_name: &str, components: &[SbomComponent]) -> Value {
    let comps: Vec<Value> = components
        .iter()
        .map(|c| {
            let mut licenses = Vec::new();
            if !c.license_spdx.is_empty() && c.license_spdx != "UNKNOWN" {
                licenses.push(json!({ "license": { "id": c.license_spdx } }));
            }
            json!({
                "type": "library",
                "bom-ref": c.purl,
                "supplier": { "name": c.ecosystem },
                "name": c.name,
                "version": c.version,
                "purl": c.purl,
                "licenses": licenses,
                "properties": [
                    { "name": "fdai:ecosystem", "value": c.ecosystem },
                    { "name": "fdai:direct", "value": if c.direct { "true" } else { "false" } },
                    { "name": "fdai:vex_status", "value": c.vex_status },
                    { "name": "fdai:lockfile", "value": c.lockfile_path }
                ]
            })
        })
        .collect();

    // Build top-level CycloneDX 1.5 VEX `vulnerabilities[]` entries.
    let mut vuln_affects: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in components {
        for vid in &c.vulnerability_ids {
            vuln_affects
                .entry(vid.clone())
                .or_default()
                .push(c.purl.clone());
        }
    }
    let vulnerabilities: Vec<Value> = vuln_affects
        .into_iter()
        .map(|(vid, refs)| {
            json!({
                "id": vid,
                "analysis": { "state": "exploitable" },
                "affects": refs.into_iter().map(|r| json!({ "ref": r })).collect::<Vec<_>>()
            })
        })
        .collect();

    let dep_refs: Vec<String> = components.iter().map(|c| c.purl.clone()).collect();
    let seed_hex = crate::osv::sha256_hex_bytes(format!("fdai-cdx-1.5|{repo_name}|{}", components.len()).as_bytes());
    let serial = format!(
        "urn:uuid:{}-{}-4{}-a{}-{}",
        &seed_hex[0..8],
        &seed_hex[8..12],
        &seed_hex[13..16],
        &seed_hex[17..20],
        &seed_hex[20..32]
    );
    let ts_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let rfc3339_ts = unix_s_to_rfc3339(ts_unix);

    json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": serial,
        "version": 1,
        "metadata": {
            "timestamp": rfc3339_ts,
            "component": {
                "type": "application",
                "bom-ref": format!("pkg:generic/{repo_name}"),
                "supplier": { "name": "FDAI" },
                "name": repo_name,
                "version": "1.0.0"
            },
            "tools": [{
                "vendor": "FDAI",
                "name": "fdai-code-analyzer/analyzer-sca",
                "version": env!("CARGO_PKG_VERSION")
            }]
        },
        "components": comps,
        "dependencies": [{
            "ref": format!("pkg:generic/{repo_name}"),
            "dependsOn": dep_refs
        }],
        "vulnerabilities": vulnerabilities
    })
}

/// Validates a CycloneDX 1.5 JSON document against CISA/NTIA SBOM Minimum Elements.
#[must_use]
pub fn validate_cyclonedx_ntia_compliance(doc: &Value) -> Value {
    let has_format = doc.get("bomFormat").and_then(Value::as_str) == Some("CycloneDX");
    let has_spec = doc
        .get("specVersion")
        .and_then(Value::as_str)
        .is_some_and(|v| v == "1.5" || v == "1.6");
    let has_serial = doc
        .get("serialNumber")
        .and_then(Value::as_str)
        .is_some_and(|s| s.starts_with("urn:uuid:"));
    let has_timestamp = doc
        .pointer("/metadata/timestamp")
        .and_then(Value::as_str)
        .is_some_and(|s| s.len() >= 20 && s.contains('T') && s.ends_with('Z') && !s.contains("+unix:"));
    let has_author = doc
        .pointer("/metadata/tools")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let comps = doc
        .get("components")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let comps_with_supplier_name_ver_purl = comps
        .iter()
        .filter(|c| {
            c.get("name").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
                && c.get("version").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
                && c.get("purl").and_then(Value::as_str).is_some_and(|s| s.starts_with("pkg:"))
        })
        .count();
    let has_dependencies = doc
        .get("dependencies")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let ntia_compliant = has_format
        && has_spec
        && has_serial
        && has_timestamp
        && has_author
        && has_dependencies
        && (comps.is_empty() || comps_with_supplier_name_ver_purl == comps.len());

    json!({
        "ntia_minimum_elements_compliant": ntia_compliant,
        "cyclonedx_format_ok": has_format && has_spec,
        "has_serial_number": has_serial,
        "has_timestamp": has_timestamp,
        "has_author_tool": has_author,
        "has_dependency_graph": has_dependencies,
        "components_total": comps.len(),
        "components_complete": comps_with_supplier_name_ver_purl,
        "vex_vulnerabilities_count": doc.get("vulnerabilities").and_then(Value::as_array).map_or(0, Vec::len)
    })
}

fn sanitize_spdx_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '.' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    if out.is_empty() {
        String::from("pkg")
    } else {
        out
    }
}

/// Serializes components into standards-compliant SPDX 2.3 JSON (`spdxVersion: "SPDX-2.3"`)
/// satisfying CISA/NTIA SBOM Minimum Elements alongside CycloneDX 1.5.
#[must_use]
pub fn to_spdx_2_3(repo_name: &str, components: &[SbomComponent]) -> Value {
    let ts_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let rfc3339_ts = unix_s_to_rfc3339(ts_unix);
    let root_spdx_id = format!("SPDXRef-Root-{}", sanitize_spdx_id(repo_name));
    let seed = crate::osv::sha256_hex_bytes(format!("fdai-spdx-2.3|{repo_name}|{}", components.len()).as_bytes());
    let doc_namespace = format!("https://spdx.fdai.local/spdxdocs/{repo_name}-{}", &seed[..16]);

    let mut packages: Vec<Value> = Vec::with_capacity(components.len() + 1);
    let mut relationships: Vec<Value> = Vec::with_capacity(components.len() + 1);

    packages.push(json!({
        "SPDXID": root_spdx_id,
        "name": repo_name,
        "versionInfo": "1.0.0",
        "supplier": "Organization: FDAI",
        "downloadLocation": "NOASSERTION",
        "filesAnalyzed": false,
        "licenseConcluded": "NOASSERTION",
        "licenseDeclared": "NOASSERTION"
    }));
    relationships.push(json!({
        "spdxElementId": "SPDXRef-DOCUMENT",
        "relationshipType": "DESCRIBES",
        "relatedSpdxElement": root_spdx_id
    }));

    for (idx, c) in components.iter().enumerate() {
        let pkg_id = format!(
            "SPDXRef-Pkg-{}-{}",
            idx + 1,
            sanitize_spdx_id(&format!("{}-{}", c.name, c.version))
        );
        let lic = if c.license_spdx.is_empty() || c.license_spdx == "UNKNOWN" {
            "NOASSERTION"
        } else {
            c.license_spdx.as_str()
        };
        packages.push(json!({
            "SPDXID": pkg_id,
            "name": c.name,
            "versionInfo": c.version,
            "supplier": format!("Organization: {}", c.ecosystem),
            "downloadLocation": "NOASSERTION",
            "filesAnalyzed": false,
            "licenseConcluded": lic,
            "licenseDeclared": lic,
            "externalRefs": [{
                "referenceCategory": "PACKAGE-MANAGER",
                "referenceType": "purl",
                "referenceLocator": c.purl
            }]
        }));
        relationships.push(json!({
            "spdxElementId": root_spdx_id,
            "relationshipType": "DEPENDS_ON",
            "relatedSpdxElement": pkg_id
        }));
    }

    json!({
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": format!("{repo_name}-sbom"),
        "documentNamespace": doc_namespace,
        "creationInfo": {
            "created": rfc3339_ts,
            "creators": [
                format!("Tool: fdai-code-analyzer-{}", env!("CARGO_PKG_VERSION")),
                "Organization: FDAI"
            ]
        },
        "packages": packages,
        "relationships": relationships
    })
}

/// Validates an SPDX 2.3 JSON document against SPDX 2.3 & NTIA Minimum Elements.
#[must_use]
pub fn validate_spdx_2_3_compliance(doc: &Value) -> Value {
    let has_version = doc.get("spdxVersion").and_then(Value::as_str) == Some("SPDX-2.3");
    let has_data_license = doc.get("dataLicense").and_then(Value::as_str) == Some("CC0-1.0");
    let has_spdx_id = doc.get("SPDXID").and_then(Value::as_str) == Some("SPDXRef-DOCUMENT");
    let has_namespace = doc
        .get("documentNamespace")
        .and_then(Value::as_str)
        .is_some_and(|s| s.starts_with("https://"));
    let has_timestamp = doc
        .pointer("/creationInfo/created")
        .and_then(Value::as_str)
        .is_some_and(|s| s.len() >= 20 && s.contains('T') && s.ends_with('Z'));
    let has_creators = doc
        .pointer("/creationInfo/creators")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let pkgs = doc
        .get("packages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rels = doc
        .get("relationships")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let pkgs_with_purl = pkgs
        .iter()
        .filter(|p| {
            p.get("externalRefs")
                .and_then(Value::as_array)
                .is_some_and(|refs| {
                    refs.iter().any(|r| {
                        r.get("referenceType").and_then(Value::as_str) == Some("purl")
                            && r.get("referenceLocator")
                                .and_then(Value::as_str)
                                .is_some_and(|l| l.starts_with("pkg:"))
                    })
                })
        })
        .count();
    let compliant = has_version
        && has_data_license
        && has_spdx_id
        && has_namespace
        && has_timestamp
        && has_creators
        && !pkgs.is_empty()
        && rels > 0;

    json!({
        "spdx_2_3_compliant": compliant,
        "ntia_minimum_elements_compliant": compliant,
        "spdx_version_ok": has_version,
        "has_timestamp": has_timestamp,
        "has_creators": has_creators,
        "packages_total": pkgs.len(),
        "packages_with_purl": pkgs_with_purl,
        "relationships_count": rels
    })
}

/// Generates an OpenVEX v0.2.0 document from SCA findings using code-graph reachability proof:
/// - `reachable` -> `status: "affected"`
/// - `direct_unused` / `transitive_only` -> `status: "not_affected"`, `justification: "vulnerable_code_not_in_execute_path"`.
#[must_use]
pub fn to_openvex_0_2_0(repo_name: &str, findings: &[crate::ScaFinding]) -> Value {
    let ts_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let rfc3339_ts = unix_s_to_rfc3339(ts_unix);
    let seed = crate::osv::sha256_hex_bytes(
        format!("fdai-openvex-0.2.0|{repo_name}|{}", findings.len()).as_bytes(),
    );
    let statements: Vec<Value> = findings
        .iter()
        .map(|f| {
            let reachable = matches!(
                f.code_reachability,
                crate::reachability::CodeReachabilityStatus::Reachable
            );
            if reachable {
                json!({
                    "vulnerability": {
                        "name": f.rule_id,
                        "aliases": f.aliases,
                        "description": f.summary
                    },
                    "products": [{
                        "@id": f.purl,
                        "identifiers": { "purl": f.purl }
                    }],
                    "status": "affected",
                    "action_statement": match &f.fixed_version {
                        Some(v) => format!("Upgrade {} to {v}", f.package_name),
                        None => format!("Mitigate or replace vulnerable dependency {}", f.package_name),
                    },
                    "timestamp": rfc3339_ts
                })
            } else {
                json!({
                    "vulnerability": {
                        "name": f.rule_id,
                        "aliases": f.aliases,
                        "description": f.summary
                    },
                    "products": [{
                        "@id": f.purl,
                        "identifiers": { "purl": f.purl }
                    }],
                    "status": "not_affected",
                    "justification": "vulnerable_code_not_in_execute_path",
                    "impact_statement": format!(
                        "FDAI code-graph reachability confirmed '{}' ({}) is not imported/invoked in repository execute path",
                        f.package_name,
                        f.code_reachability.as_str()
                    ),
                    "timestamp": rfc3339_ts
                })
            }
        })
        .collect();
    json!({
        "@context": "https://openvex.dev/ns/v0.2.0",
        "@id": format!("https://openvex.fdai.local/docs/{repo_name}-{}", &seed[..16]),
        "author": "FDAI Code Security Analyzer",
        "role": "automated-reachability-vex-generator",
        "timestamp": rfc3339_ts,
        "version": 1,
        "statements": statements
    })
}

/// Validates an OpenVEX v0.2.0 JSON document (mandatory context, author, timestamp, and justified `not_affected` waivers).
#[must_use]
pub fn validate_openvex_compliance(doc: &Value) -> Value {
    let ctx_ok = doc
        .get("@context")
        .and_then(Value::as_str)
        .is_some_and(|s| s.contains("openvex.dev/ns/v0.2"));
    let has_id = doc
        .get("@id")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    let has_author = doc
        .get("author")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    let has_timestamp = doc
        .get("timestamp")
        .and_then(Value::as_str)
        .is_some_and(|s| s.len() >= 20 && s.contains('T') && s.ends_with('Z'));
    let stmts = doc
        .get("statements")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let unjustified_not_affected = stmts
        .iter()
        .filter(|s| {
            s.get("status").and_then(Value::as_str) == Some("not_affected")
                && s.get("justification")
                    .and_then(Value::as_str)
                    .is_none_or(|j| j.trim().is_empty())
        })
        .count();
    let compliant = ctx_ok && has_id && has_author && has_timestamp && unjustified_not_affected == 0;
    json!({
        "openvex_0_2_compliant": compliant,
        "has_timestamp": has_timestamp,
        "has_author": has_author,
        "statements_total": stmts.len(),
        "unjustified_not_affected_count": unjustified_not_affected
    })
}


pub const MAX_SBOM_COMPONENTS: usize = 50_000;

pub fn sanitize_sbom_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(512)
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_spdx_or_and_conjunctions_accurately() {
        let forbidden = vec![
            String::from("AGPL-3.0"),
            String::from("GPL-3.0"),
            String::from("SSPL-1.0"),
        ];
        // Dual-licensed MIT OR GPL-3.0 allows selecting MIT -> NOT forbidden.
        assert!(!is_license_forbidden("MIT OR GPL-3.0", &forbidden));
        assert!(!is_license_forbidden("(Apache-2.0 OR GPL-3.0-only)", &forbidden));
        // Conjunction MIT AND GPL-3.0 requires both -> forbidden.
        assert!(is_license_forbidden("MIT AND GPL-3.0", &forbidden));
        // All OR branches forbidden -> forbidden.
        assert!(is_license_forbidden("GPL-3.0-only OR AGPL-3.0-or-later", &forbidden));
        // Exact match -> forbidden; unrelated MIT -> allowed; SPDX WITH exceptions honored.
        assert!(is_license_forbidden("AGPL-3.0-only", &forbidden));
        assert!(!is_license_forbidden("MIT", &forbidden));
        assert!(!is_license_forbidden("Apache-2.0 WITH LLVM-exception", &forbidden));
        assert!(!is_license_forbidden("GPL-2.0-only WITH Classpath-exception-2.0", &[String::from("GPL-2.0")]));
        // RFC 3339 UTC timestamp & NTIA Minimum Elements self-validation.
        assert_eq!(unix_s_to_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(unix_s_to_rfc3339(1_700_000_000), "2023-11-14T22:13:20Z");

        // OpenVEX 0.2.0 reachability-driven export & compliance check
        let findings = vec![
            crate::ScaFinding {
                rule_id: String::from("CVE-2026-10001"),
                advisory_id: String::from("GHSA-demo-0001"),
                aliases: vec![String::from("CVE-2026-10001")],
                cwe_ids: vec![String::from("CWE-502")],
                ecosystem: String::from("PyPI"),
                package_name: String::from("pillow"),
                installed_version: String::from("12.2.0"),
                fixed_version: Some(String::from("12.2.1")),
                purl: String::from("pkg:pypi/pillow@12.2.0"),
                lockfile_path: String::from("requirements.txt"),
                lockfile_line: 1,
                severity: String::from("critical"),
                cvss_score: Some(9.8),
                summary: String::from("Reachable demo CVE"),
                unmaintained: false,
                direct: true,
                code_reachability: crate::reachability::CodeReachabilityStatus::Reachable,
                reachable_sites: Vec::new(),
                is_kev: true,
                kev_date_added: None,
                epss_score: Some(0.92),
                exploitability_score: 0.95,
                introduced_by: Vec::new(),
            },
            crate::ScaFinding {
                rule_id: String::from("CVE-2026-10002"),
                advisory_id: String::from("GHSA-demo-0002"),
                aliases: vec![String::from("CVE-2026-10002")],
                cwe_ids: vec![String::from("CWE-400")],
                ecosystem: String::from("PyPI"),
                package_name: String::from("unused-dep"),
                installed_version: String::from("1.0.0"),
                fixed_version: Some(String::from("1.0.1")),
                purl: String::from("pkg:pypi/unused-dep@1.0.0"),
                lockfile_path: String::from("requirements.txt"),
                lockfile_line: 2,
                severity: String::from("medium"),
                cvss_score: Some(5.3),
                summary: String::from("Unreachable transitive demo CVE"),
                unmaintained: false,
                direct: false,
                code_reachability: crate::reachability::CodeReachabilityStatus::TransitiveOnly,
                reachable_sites: Vec::new(),
                is_kev: false,
                kev_date_added: None,
                epss_score: Some(0.02),
                exploitability_score: 0.1,
                introduced_by: Vec::new(),
            },
        ];
        let vex = to_openvex_0_2_0("fdai-demo", &findings);
        let verdict = validate_openvex_compliance(&vex);
        assert_eq!(verdict["openvex_0_2_compliant"], serde_json::json!(true));
        assert_eq!(verdict["statements_total"], serde_json::json!(2));
        assert_eq!(verdict["unjustified_not_affected_count"], serde_json::json!(0));
        assert_eq!(vex["statements"][0]["status"], serde_json::json!("affected"));
        assert_eq!(vex["statements"][1]["status"], serde_json::json!("not_affected"));
        assert_eq!(
            vex["statements"][1]["justification"],
            serde_json::json!("vulnerable_code_not_in_execute_path")
        );
        let cdx = to_cyclonedx_1_5("demo-app", &[]);
        let v = validate_cyclonedx_ntia_compliance(&cdx);
        assert_eq!(v.get("ntia_minimum_elements_compliant").and_then(Value::as_bool), Some(true));
    }

    #[test]
    fn paren_precedence_blocks_required_copyleft_even_with_or_branch() {
        let forbidden = vec![String::from("AGPL-3.0"), String::from("GPL-3.0")];
        // Required AGPL-3.0 combined with an OR choice MUST be forbidden
        assert!(is_license_forbidden("(MIT OR Apache-2.0) AND AGPL-3.0", &forbidden));
        assert!(is_license_forbidden("AGPL-3.0 AND (MIT OR BSD-3-Clause)", &forbidden));
        // Genuine dual-license choice where one option is permissive MUST be allowed
        assert!(!is_license_forbidden("(MIT AND Apache-2.0) OR AGPL-3.0", &forbidden));
        assert!(!is_license_forbidden("MIT OR GPL-3.0", &forbidden));
        // Excessive nesting depth fails closed (forbidden = true)
        let deep = format!("{}MIT{}", "(".repeat(40), ")".repeat(40));
        assert!(is_license_forbidden(&deep, &forbidden));
    }
}
