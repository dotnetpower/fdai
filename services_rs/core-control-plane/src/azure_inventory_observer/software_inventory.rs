// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The software that Defender for Cloud knows on each machine, and the registry images in which it found a
//! vulnerability. The Console compares the software with every new vulnerability list and looks up which
//! running service uses such an image. Only names and versions are kept.

use super::defender_cves::extract_cve_ids_from_text;
use super::*;

const KEY: &str = "azure_inventory:software";
const REGISTRY_IMAGES_KEY: &str = "runtime:cloud-registry-images:v1";
const READ_EVERY_MS: i64 = 60 * 60 * 1_000;
const MAX_ITEMS: usize = 5_000;
const MAX_IMAGE_FINDINGS: usize = 50_000;

/// One row for a sixteenth of a machine, because Resource Graph cuts a longer list.
const SOFTWARE_KQL: &str = concat!(
    "securityresources ",
    "| where type =~ 'microsoft.security/softwareinventories' ",
    "| extend machine = tolower(tostring(coalesce(properties.azureVmId, split(id, '/providers/Microsoft.Security/')[0]))) ",
    "| where isnotempty(machine) ",
    "| extend item = strcat(tostring(properties.vendor), '|', tostring(properties.softwareName), '|', tostring(properties.version)) ",
    "| summarize items = make_list(item, 1000), found = count() ",
    "by machine, system = tostring(properties.osPlatform), part = hash(item, 16)"
);

/// The software of each machine, and the machines of which Azure did not return all of it.
fn machines(rows: &[Value]) -> BTreeMap<String, Value> {
    let mut found: BTreeMap<String, (String, BTreeSet<&str>, bool)> = BTreeMap::new();
    for row in rows {
        let Some(machine) = row["machine"].as_str().filter(|id| id.starts_with("/subscriptions/")) else { continue };
        let of = found.entry(to_neutral_id(machine)).or_default();
        of.0 = row["system"].as_str().unwrap_or("").to_ascii_lowercase();
        let items = row["items"].as_array().map_or(&[][..], Vec::as_slice);
        // A name with a control character would start a line of its own later.
        of.1.extend(items.iter().filter_map(Value::as_str).filter(|item| !item.chars().any(char::is_control)));
        of.2 |= row["found"].as_u64().is_some_and(|all| all > items.len() as u64);
    }
    let json = |(system, items, cut): (String, BTreeSet<&str>, bool)| {
        let cut = cut || items.len() > MAX_ITEMS;
        json!({ "system": system, "items": items.into_iter().take(MAX_ITEMS).collect::<Vec<_>>(), "cut": cut })
    };
    found.into_iter().map(|(id, of)| (id, json(of))).collect()
}

/// `{registry, image, cve, severity, package, version, fixed}` of each finding that names its image. The
/// finding of the registry alone would not say which image to replace.
fn registry_images(rows: &[Value]) -> Vec<Value> {
    let mut found = Vec::new();
    for row in rows {
        let more = &row["properties"]["additionalData"];
        let text = |path: &str| more.pointer(path).and_then(Value::as_str).unwrap_or("").trim();
        let either = |a: &str, b: &str| if text(a).is_empty() { text(b).to_owned() } else { text(a).to_owned() };
        let repository = either("/artifactDetails/repositoryName", "/repositoryName");
        let digest = either("/artifactDetails/digest", "/imageDigest");
        let host = either("/artifactDetails/registryHost", "/registryHost");
        if repository.is_empty() || host.is_empty() || !digest.starts_with("sha256:") {
            continue;
        }
        let ids = extract_cve_ids_from_text(&format!("{} {more}", row["properties"]["id"]));
        let tag = more.pointer("/artifactDetails/tags/0").and_then(Value::as_str).map(|tag| format!(":{tag}")).unwrap_or_default();
        for cve in ids {
            found.push(json!({
                "image": format!("{host}/{repository}{tag}@{digest}").to_ascii_lowercase(), "cve": cve,
                "severity": row.pointer("/properties/status/severity").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase(),
                "package": text("/softwareDetails/packageName"), "version": text("/softwareDetails/version"),
                "fixed": text("/softwareDetails/fixedVersion"),
            }));
        }
        if found.len() >= MAX_IMAGE_FINDINGS {
            break;
        }
    }
    found
}

fn upsert(key: &str, value: &Value) -> String {
    // Nothing is written when nothing changed, so the time says when the software last changed.
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, clock_timestamp()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = clock_timestamp() \
         WHERE state_kv.value IS DISTINCT FROM EXCLUDED.value",
        pg_quote_literal(key),
        pg_quote_literal(&value.to_string())
    )
}

/// Keeps which registry images have a vulnerability, as Defender said in this cycle.
pub(super) async fn store_registry_images(dsn: Option<&str>, defender_rows: &[Value], complete: bool) -> Result<(), String> {
    let Some(dsn) = dsn.filter(|_| complete) else {
        return Ok(());
    };
    let found = registry_images(defender_rows);
    let cut = found.len() >= MAX_IMAGE_FINDINGS;
    PgWireClient::query_once(&PgConnectionConfig::from_dsn(dsn)?, &upsert(REGISTRY_IMAGES_KEY, &json!({ "found": found, "cut": cut }))).await.map(|_| ())
}

/// Stores the software of each machine about once an hour. An incomplete answer removes nothing.
pub(super) async fn store_software(dsn: Option<&str>, arm_base: &str, token: &str, subscriptions: &[String], read: &BTreeSet<String>) -> Result<(), String> {
    let Some(dsn) = dsn else {
        return Ok(());
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)?;
    let now_ms = current_unix_ms();
    let known = PgWireClient::query_once(&cfg, &format!("SELECT value->>'read_ms' FROM state_kv WHERE key = '{KEY}'")).await?;
    let last = known.rows.first().and_then(|row| row.first()?.as_deref()?.parse::<i64>().ok());
    if last.is_some_and(|last| last + READ_EVERY_MS > now_ms) {
        return Ok(());
    }
    let answer = query_arg_paginated(arm_base, token, subscriptions, SOFTWARE_KQL).await?;
    let machines = machines(&answer.rows);
    for (id, software) in &machines {
        PgWireClient::query_once(&cfg, &upsert(&format!("{KEY}:{id}"), software)).await?;
    }
    if !answer.complete {
        return Err(String::from("the list of installed software is incomplete"));
    }
    // A machine that Defender no longer reports, in a subscription that could be read.
    let stored = PgWireClient::query_once(&cfg, &format!("SELECT key FROM state_kv WHERE starts_with(key, '{KEY}:')")).await?;
    for key in stored.rows.iter().filter_map(|row| row.first()?.as_deref()) {
        let id = key.trim_start_matches(KEY).trim_start_matches(':');
        if !machines.contains_key(id) && id.split('/').next().is_some_and(|scope| read.contains(scope)) {
            PgWireClient::query_once(&cfg, &format!("DELETE FROM state_kv WHERE key = {}", pg_quote_literal(key))).await?;
        }
    }
    PgWireClient::query_once(&cfg, &upsert(KEY, &json!({ "read_ms": now_ms, "machines": machines.len() }))).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_a_machine_become_one_list_and_a_cut_list_says_so() {
        let vm = "/subscriptions/sub-1/resourcegroups/rg-1/providers/microsoft.compute/virtualmachines/vm-1";
        let row = |items: Value, found: u64| json!({ "machine": vm, "system": "linux", "items": items, "found": found });
        let one = machines(&[row(json!(["ubuntu|openssl_for_linux|3.0.2", "bad|na\tme|1"]), 2), row(json!(["ubuntu|curl_for_linux|8.5"]), 1)]);
        assert_eq!(one[&to_neutral_id(vm)], json!({ "system": "linux", "items": ["ubuntu|curl_for_linux|8.5", "ubuntu|openssl_for_linux|3.0.2"], "cut": false }));
        let cut = machines(&[row(json!(["a|b|1"]), 1001)]);
        assert_eq!(cut[&to_neutral_id(vm)]["cut"], true);
        assert!(machines(&[json!({ "machine": "", "items": ["a|b|1"] })]).is_empty());
    }

    #[test]
    fn a_registry_finding_keeps_its_image_and_package() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let row = json!({ "properties": { "id": "CVE-2026-0001", "status": { "code": "Unhealthy", "severity": "High" }, "additionalData": {
            "assessedResourceType": "AzureContainerRegistryVulnerability",
            "artifactDetails": { "repositoryName": "shop/web", "registryHost": "Reg.azurecr.io", "digest": digest, "tags": ["1"] },
            "softwareDetails": { "packageName": "openssl", "version": "3.0.1", "fixedVersion": "3.0.2" } } } });
        let found = registry_images(&[row, json!({ "properties": { "id": "CVE-2026-0002", "additionalData": {} } })]);
        assert_eq!(found, [json!({ "image": format!("reg.azurecr.io/shop/web:1@{digest}"), "cve": "CVE-2026-0001", "severity": "high",
            "package": "openssl", "version": "3.0.1", "fixed": "3.0.2" })]);
    }
}
