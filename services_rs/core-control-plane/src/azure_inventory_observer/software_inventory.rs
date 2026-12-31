// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The software that Defender for Cloud knows on each machine, and the registry images in which it found a
//! vulnerability. The Console compares the software with every new vulnerability list and looks up which
//! running service uses such an image. Only names and versions are kept.

use super::defender_cves::extract_cve_ids_from_text;
use super::*;

const KEY: &str = "azure_inventory:software";
const REGISTRY_IMAGES_KEY: &str = "runtime:cloud-registry-images:v1";
const SCALE_SET_KEY: &str = "runtime:scale-set-instances:v1";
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

/// The instances of a uniform scale set are no resources of their own. The machines of a flexible one are.
const SCALE_SET_KQL: &str = concat!(
    "computeresources ",
    "| where type =~ 'microsoft.compute/virtualmachinescalesets/virtualmachines' ",
    "| project id = tolower(id), state = tolower(tostring(properties.extended.instanceView.powerState.code))"
);

/// `{set: {instance: runs}}`. An instance without a known state counts as running, so that it stays visible.
fn scale_sets(rows: &[Value]) -> BTreeMap<String, BTreeMap<String, bool>> {
    let mut found: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
    for row in rows {
        let Some((set, number)) = row["id"].as_str().and_then(|id| id.rsplit_once("/virtualmachines/")) else { continue };
        if set.starts_with("/subscriptions/") && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
            let state = row["state"].as_str().unwrap_or("");
            found.entry(to_neutral_id(set)).or_default().insert(number.to_owned(), state.is_empty() || state.ends_with("/running"));
        }
    }
    found
}

/// Keeps which instances each scale set has, about once an hour. An incomplete answer changes nothing.
pub(super) async fn store_scale_sets(dsn: Option<&str>, arm_base: &str, token: &str, subscriptions: &[String], read: &BTreeSet<String>) -> Result<(), String> {
    let Some(dsn) = dsn else {
        return Ok(());
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)?;
    let now_ms = current_unix_ms();
    let known = PgWireClient::query_once(&cfg, &format!("SELECT value::text FROM state_kv WHERE key = '{SCALE_SET_KEY}'")).await?;
    let known: Value = known.rows.first().and_then(|row| serde_json::from_str(row.first()?.as_deref()?).ok()).unwrap_or_default();
    if known["read_ms"].as_i64().is_some_and(|last| last + READ_EVERY_MS > now_ms) {
        return Ok(());
    }
    let answer = query_arg_paginated(arm_base, token, subscriptions, SCALE_SET_KQL).await?;
    if !answer.complete {
        return Err(String::from("the list of scale set instances is incomplete"));
    }
    let mut sets = json!(scale_sets(&answer.rows));
    // A subscription that could not be read keeps what was known.
    for (id, instances) in known["sets"].as_object().into_iter().flatten() {
        if id.split('/').next().is_some_and(|scope| !read.contains(scope)) {
            sets[id] = instances.clone();
        }
    }
    PgWireClient::query_once(&cfg, &upsert(SCALE_SET_KEY, &json!({ "read_ms": now_ms, "sets": sets }))).await.map(|_| ())
}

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
    fn the_instances_of_a_scale_set_are_kept_with_their_state() {
        let set = "/subscriptions/sub-1/resourcegroups/rg-1/providers/microsoft.compute/virtualmachinescalesets/set-1";
        let row = |rest: &str, state: &str| json!({ "id": format!("{set}{rest}"), "state": state });
        let found = scale_sets(&[
            row("/virtualmachines/0", "powerstate/running"),
            row("/virtualmachines/7", "powerstate/deallocated"),
            row("/virtualmachines/8", ""),
            row("/virtualmachines/x'y", "powerstate/running"),
            row("", "powerstate/running"),
        ]);
        assert_eq!(json!(found), json!({ to_neutral_id(set): { "0": true, "7": false, "8": true } }));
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

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_instances_are_stored_and_an_incomplete_answer_changes_nothing() {
        super::super::cycle_lock::pg_tests::with_temp_database(|db| async move {
            let answer = |number: &str, truncated: &str| {
                let id = format!("/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.compute/virtualmachinescalesets/set-1/virtualmachines/{number}");
                json!({ "data": [{ "id": id, "state": "powerstate/running" }], "resultTruncated": truncated }).to_string()
            };
            let serve = |body: String| async move {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
                let base = format!("http://{}", listener.local_addr().expect("address"));
                let app = fdai_http_runtime::axum::Router::new().fallback(move || std::future::ready(body.clone()));
                tokio::spawn(async move { fdai_http_runtime::axum::serve(listener, app).await });
                base
            };
            let sql = |statement: String| {
                let config = db.config.clone();
                async move { PgWireClient::query_once(&config, &statement).await.expect("query").rows.into_iter().next().and_then(|row| row.into_iter().next().flatten()).unwrap_or_default() }
            };
            let sets = || sql(format!("SELECT (value->'sets')::text FROM state_kv WHERE key = '{SCALE_SET_KEY}'"));
            let scope = to_neutral_id("/subscriptions/sub-1/x").split('/').next().expect("scope").to_owned();
            let (subscriptions, read) = ([String::from("sub-1")], BTreeSet::from([scope]));
            let store = |base: String| { let (dsn, subscriptions, read) = (&db.dsn, &subscriptions, &read); async move { store_scale_sets(Some(dsn), &base, "token", subscriptions, read).await } };

            store(serve(answer("0", "false")).await).await.expect("stored");
            let first = sets().await;
            assert!(first.contains(r#"{"0": true}"#), "{first}");
            store(serve(answer("1", "false")).await).await.expect("within the hour nothing is asked");
            assert_eq!(sets().await, first);
            sql(format!("UPDATE state_kv SET value = jsonb_set(value, '{{read_ms}}', '0') WHERE key = '{SCALE_SET_KEY}'")).await;
            assert!(store(serve(answer("1", "true")).await).await.is_err());
            assert_eq!(sets().await, first, "an incomplete answer");
            store(serve(answer("1", "false")).await).await.expect("stored");
            assert!(sets().await.contains(r#"{"1": true}"#), "instance 0 is gone");
            Ok(())
        })
        .await;
    }
}
