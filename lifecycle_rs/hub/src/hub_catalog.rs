//! Lifecycle Hub live Release Hub integration, TUF/Ed25519 catalog adoption, local channels, and governance sub-APIs.

use crate::hub_state::{
    compute_settings_digest, is_valid_installation_id, sha256_hex,
    AcceptedCatalogRelease, AcceptedCatalogState, EntityRecord, HubError, InstallationRecord,
    LifecycleHubState, PersistedLifecycleHubData, MAX_CATALOG_BYTES,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::{HeaderMap, Request as HyperRequest};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::time::Duration;

/// Strictly normalize a Release Hub endpoint origin (HTTP loopback-only or HTTPS:443; no path/query/credentials).
pub fn normalize_release_hub_endpoint(raw: &str) -> Result<String, HubError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2048
        || trimmed.bytes().any(|b| b < 32 || b == 127 || b.is_ascii_whitespace() || b == b'\\' || b == b'%')
    {
        return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
    }
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("http://") {
        ("http", r)
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r)
    } else {
        return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
    };
    if rest.contains('@') || rest.contains('?') || rest.contains('#') {
        return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
    }
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    if authority.is_empty() || authority.contains('/') {
        return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
    }
    let (host, port_opt): (&str, Option<u16>) = if authority.starts_with('[') {
        let Some(end_br) = authority.find(']') else {
            return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
        };
        let h = &authority[1..end_br];
        let after = &authority[end_br + 1..];
        let p = if after.is_empty() {
            None
        } else if let Some(ps) = after.strip_prefix(':') {
            Some(ps.parse::<u16>().map_err(|_| HubError::unprocessable("release_hub_endpoint_invalid"))?)
        } else {
            return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
        };
        (h, p)
    } else if let Some((h, ps)) = authority.rsplit_once(':') {
        let p = ps.parse::<u16>().map_err(|_| HubError::unprocessable("release_hub_endpoint_invalid"))?;
        (h, Some(p))
    } else {
        (authority, None)
    };
    if let Some(p) = port_opt {
        if p == 0 {
            return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
        }
    }
    let host_lower = host.to_ascii_lowercase();
    if scheme == "http" {
        let is_loopback = host_lower == "localhost"
            || host_lower.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
        if !is_loopback {
            return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
        }
    } else if port_opt.is_some_and(|p| p != 443) {
        return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
    }
    let canon_host = if host_lower.contains(':') { format!("[{host_lower}]") } else { host_lower };
    let default_port = if scheme == "http" { 80 } else { 443 };
    let norm = match port_opt {
        Some(p) if p != default_port => format!("{scheme}://{canon_host}:{p}"),
        _ => format!("{scheme}://{canon_host}"),
    };
    Ok(norm)
}

pub async fn fetch_http_get_bounded(url: &str, max_bytes: usize) -> Result<(u16, HeaderMap, Vec<u8>), HubError> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let mut builder = HyperRequest::builder()
        .method("GET")
        .uri(url)
        .header("accept", "application/json")
        .header("user-agent", "fdai-lifecycle-hub/1.0");
    if let Ok(tok) = std::env::var("FDAI_RELEASE_HUB_BEARER_TOKEN") {
        let trimmed = tok.trim();
        if !trimmed.is_empty() && !trimmed.bytes().any(|b| b < 32 || b == 127) {
            builder = builder.header("authorization", format!("Bearer {trimmed}"));
        }
    }
    let req = builder
        .body(Full::new(Bytes::new()))
        .map_err(|_| HubError::unavailable("release_hub_unreachable"))?;
    let is_loopback_target = url.starts_with("http://127.0.0.1")
        || url.starts_with("http://localhost")
        || url.starts_with("http://[::1]");
    let connect_timeout = if is_loopback_target {
        Duration::from_millis(1500)
    } else {
        Duration::from_secs(5)
    };
    let resp = tokio::time::timeout(connect_timeout, client.request(req))
        .await
        .map_err(|_| HubError::unavailable("release_hub_timeout"))?
        .map_err(|_| HubError::unavailable("release_hub_unreachable"))?;
    let status = resp.status().as_u16();
    if (300..400).contains(&status) && status != 304 {
        return Err(HubError::unavailable("release_hub_redirect_blocked"));
    }
    let headers = resp.headers().clone();
    let limited = Limited::new(resp.into_body(), max_bytes);
    let collected = tokio::time::timeout(Duration::from_secs(5), limited.collect())
        .await
        .map_err(|_| HubError::unavailable("release_hub_timeout"))?
        .map_err(|_| HubError::unavailable("release_hub_response_too_large"))?;
    let bytes = collected.to_bytes().to_vec();
    Ok((status, headers, bytes))
}

pub fn extract_release_stencil_summary(rel: &Value) -> Value {
    let parsed_manifest: Value = match rel.get("manifest") {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(Value::String(raw)) => serde_json::from_str::<Value>(raw).unwrap_or_else(|_| json!({})),
        _ => json!({}),
    };
    let stencil_obj = parsed_manifest
        .get("stencil")
        .or_else(|| rel.get("stencil"));
    let stencil_id = stencil_obj
        .and_then(|s| s.get("stencil_id"))
        .and_then(Value::as_str)
        .or_else(|| rel.get("stencil_id").and_then(Value::as_str))
        .map(String::from);
    let title = stencil_obj
        .and_then(|s| s.get("title"))
        .and_then(Value::as_str)
        .map(String::from);
    let title_ko = stencil_obj
        .and_then(|s| s.get("title_ko"))
        .and_then(Value::as_str)
        .map(String::from);
    let enabled_workloads: Vec<String> = stencil_obj
        .and_then(|s| s.get("enabled_workloads"))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let enabled_panel_ids: Vec<String> = stencil_obj
        .and_then(|s| s.get("enabled_panel_ids"))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let mut component_digests = Map::new();
    if let Some(comps) = parsed_manifest.get("components").and_then(Value::as_object) {
        for (k, v) in comps {
            if let Some(d) = v
                .as_str()
                .or_else(|| v.get("digest").and_then(Value::as_str))
                .or_else(|| v.get("image_digest").and_then(Value::as_str))
            {
                component_digests.insert(k.clone(), Value::String(d.to_string()));
            }
        }
    }
    json!({
        "stencil_id": stencil_id,
        "title": title,
        "title_ko": title_ko,
        "enabled_workloads": enabled_workloads,
        "enabled_panel_ids": enabled_panel_ids,
        "enabled_panel_count": enabled_panel_ids.len(),
        "component_digests": Value::Object(component_digests),
    })
}

pub async fn fetch_release_hub_catalog_preview(
    endpoint: &str,
    enrolled_installations: &[String],
) -> Value {
    let base = endpoint.trim_end_matches('/');
    // Prefer the public read-only catalog export so Entra-protected Release Hubs work without
    // operator credentials; fall back to /v1/catalog for legacy local endpoints that omit export.
    let export_url = format!("{base}/v1/catalog/export");
    let primary = fetch_http_get_bounded(&export_url, MAX_CATALOG_BYTES).await;
    let fetched = match primary {
        Ok((200, _, bytes)) => Ok((200, bytes)),
        Ok((404, _, _)) => {
            let legacy_url = format!("{base}/v1/catalog");
            fetch_http_get_bounded(&legacy_url, MAX_CATALOG_BYTES)
                .await
                .map(|(st, _, b)| (st, b))
        }
        Ok((status, _, bytes)) => Ok((status, bytes)),
        Err(e) => Err(e),
    };
    match fetched {
        Ok((200, bytes)) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(doc) => {
                let releases_val = doc.get("releases").cloned().unwrap_or_else(|| json!([]));
                let release_count = releases_val.as_array().map_or(0, Vec::len);
                let mut release_details = Map::new();
                if let Some(arr) = releases_val.as_array() {
                    for rel in arr {
                        if let Some(rid) = rel.get("id").and_then(Value::as_str) {
                            release_details.insert(rid.to_string(), extract_release_stencil_summary(rel));
                        }
                    }
                }
                json!({
                    "reachable": true,
                    "trusted": false,
                    "build_verification": "not-performed",
                    "endpoint": base,
                    "revision": doc.get("revision").and_then(Value::as_u64).unwrap_or(0),
                    "updated_at": doc.get("updated_at"),
                    "expires_at": doc.get("expires_at"),
                    "expired": doc.get("expired").and_then(Value::as_bool).unwrap_or(false),
                    "key_id": doc.get("key_id"),
                    "public_key_b64": doc.get("public_key_b64"),
                    "export_sha256": doc.get("export_sha256"),
                    "release_count": release_count,
                    "releases": releases_val,
                    "release_details": Value::Object(release_details),
                    "channels": doc.get("channels").cloned().unwrap_or_else(|| json!({})),
                    "enrolled_installations": enrolled_installations,
                })
            }
            Err(_) => json!({
                "reachable": false,
                "trusted": false,
                "build_verification": "not-performed",
                "endpoint": base,
                "revision": 0,
                "expired": false,
                "release_count": 0,
                "releases": [],
                "error": "invalid_release_hub_catalog",
                "enrolled_installations": enrolled_installations,
            }),
        },
        Ok((status, _)) => json!({
            "reachable": false,
            "trusted": false,
            "build_verification": "not-performed",
            "endpoint": base,
            "revision": 0,
            "expired": false,
            "release_count": 0,
            "releases": [],
            "error": format!("release_hub_http_{status}"),
            "enrolled_installations": enrolled_installations,
        }),
        Err(e) => json!({
            "reachable": false,
            "trusted": false,
            "build_verification": "not-performed",
            "endpoint": base,
            "revision": 0,
            "expired": false,
            "release_count": 0,
            "releases": [],
            "error": e.code,
            "enrolled_installations": enrolled_installations,
        }),
    }
}

pub fn parse_export_releases(export_doc: &Value) -> Vec<AcceptedCatalogRelease> {
    let mut out = Vec::new();
    let Some(arr) = export_doc.get("releases").and_then(Value::as_array) else { return out; };
    for item in arr {
        let Some(id) = item.get("id").and_then(Value::as_str) else { continue; };
        let digest = item.get("digest").and_then(Value::as_str).unwrap_or("").to_string();
        let channels: Vec<String> = item.get("channels").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        let recalled = item.get("recalled_at").is_some_and(|v| !v.is_null());
        let manifest_val = item
            .get("manifest")
            .and_then(Value::as_str)
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or_else(|| json!({}));
        let source_commit = manifest_val.get("source_commit").and_then(Value::as_str).unwrap_or("").to_string();
        let platform_tag = manifest_val.get("platform_tag").and_then(Value::as_str).unwrap_or("").to_string();
        let schema_target = manifest_val.get("schema_target").and_then(Value::as_u64);
        let schema_range = manifest_val.get("schema_range").cloned();
        let mut images = Vec::new();
        if let Some(img_obj) = manifest_val.get("images").and_then(Value::as_object) {
            for (comp, dg) in img_obj {
                if let Some(dgs) = dg.as_str() {
                    images.push(json!({"section": "workloads", "component": comp, "image_digest": dgs}));
                }
            }
        }
        out.push(AcceptedCatalogRelease {
            release_id: id.to_string(),
            digest,
            source_commit,
            platform_tag,
            channels,
            schema_target,
            schema_range,
            images,
            recall_notices: Vec::new(),
            recalled,
        });
    }
    out
}

pub fn compute_catalog_diff(
    current: Option<&AcceptedCatalogState>,
    next_releases: &[AcceptedCatalogRelease],
    next_channels: &BTreeMap<String, Vec<String>>,
) -> Value {
    let cur_map: BTreeMap<&str, &AcceptedCatalogRelease> = current
        .map(|c| c.releases.iter().map(|r| (r.release_id.as_str(), r)).collect())
        .unwrap_or_default();
    let next_map: BTreeMap<&str, &AcceptedCatalogRelease> = next_releases
        .iter()
        .map(|r| (r.release_id.as_str(), r))
        .collect();
    let mut added = Vec::new();
    let mut changed = Vec::new();
    for (id, rel) in &next_map {
        match cur_map.get(id) {
            None => added.push(json!({"release_id": id, "channels": rel.channels, "schema_target": rel.schema_target})),
            Some(old) if old.digest != rel.digest || old.recalled != rel.recalled => changed.push(Value::String((*id).to_string())),
            _ => {}
        }
    }
    let removed: Vec<Value> = cur_map
        .keys()
        .filter(|id| !next_map.contains_key(*id))
        .map(|id| Value::String((*id).to_string()))
        .collect();
    let cur_channels = current.map(|c| &c.channels);
    let mut ch_adds = Vec::new();
    let mut ch_rems = Vec::new();
    let mut new_chs = Vec::new();
    for (ch, ids) in next_channels {
        let old_set: BTreeSet<&str> = cur_channels
            .and_then(|m| m.get(ch))
            .map(|v| v.iter().map(String::as_str).collect())
            .unwrap_or_default();
        if cur_channels.is_some_and(|m| !m.contains_key(ch)) || cur_channels.is_none() {
            new_chs.push(Value::String(ch.clone()));
        }
        for id in ids {
            if !old_set.contains(id.as_str()) {
                ch_adds.push(json!({"channel": ch, "release_id": id}));
            }
        }
    }
    if let Some(cm) = cur_channels {
        for (ch, old_ids) in cm {
            let new_set: BTreeSet<&str> = next_channels
                .get(ch)
                .map(|v| v.iter().map(String::as_str).collect())
                .unwrap_or_default();
            for id in old_ids {
                if !new_set.contains(id.as_str()) {
                    ch_rems.push(json!({"channel": ch, "release_id": id}));
                }
            }
        }
    }
    json!({
        "added_releases": added,
        "removed_releases": removed,
        "changed_releases": changed,
        "channel_additions": ch_adds,
        "channel_removals": ch_rems,
        "new_channels": new_chs,
        "new_recalls": [],
        "lifted_recalls": [],
        "schema_widened": false,
    })
}

pub fn adopt_export_into_state(
    st: &LifecycleHubState,
    data: &mut PersistedLifecycleHubData,
    raw_bytes: &[u8],
    sig_b64: &str,
    key_id_hdr: Option<&str>,
    actor: &str,
    reason: &str,
) -> Result<(AcceptedCatalogState, Vec<Value>), HubError> {
    let doc: Value = serde_json::from_slice(raw_bytes).map_err(|_| HubError::unprocessable("invalid_catalog_export"))?;
    let rev = doc.get("revision").and_then(Value::as_u64).ok_or_else(|| HubError::unprocessable("invalid_catalog_export"))?;
    let expires_at = doc.get("expires_at").and_then(Value::as_str).unwrap_or("").to_string();
    let now_check = format_utc_rfc3339_now();
    if expires_at.is_empty() || expires_at.as_str() <= now_check.as_str() {
        return Err(HubError::conflict("catalog_expired"));
    }
    let export_sha = sha256_hex(raw_bytes);

    if let Some(ref pinned_pk) = data.catalog_trust.trusted_public_key_b64 {
        if let Some(ref pinned_kid) = data.catalog_trust.trusted_key_id {
            if let Some(hdr_kid) = key_id_hdr {
                if hdr_kid != pinned_kid {
                    return Err(HubError::conflict("untrusted_catalog_key_id"));
                }
            }
        }
        if !LifecycleHubState::verify_ed25519_b64(pinned_pk, raw_bytes, sig_b64) {
            return Err(HubError::conflict("catalog_signature_invalid"));
        }
    }
    if let Some(ref cur) = data.accepted_catalog {
        if rev < cur.revision {
            return Err(HubError::conflict("catalog_rollback_blocked"));
        }
    }
    let releases = parse_export_releases(&doc);
    let mut channels = BTreeMap::new();
    if let Some(ch_obj) = doc.get("channels").and_then(Value::as_object) {
        for (ch, v) in ch_obj {
            if let Some(arr) = v.as_array() {
                channels.insert(ch.clone(), arr.iter().filter_map(Value::as_str).map(String::from).collect());
            }
        }
    }
    let accepted = AcceptedCatalogState {
        revision: rev,
        sha256: export_sha.clone(),
        expires_at,
        releases,
        channels,
    };
    data.accepted_catalog = Some(accepted.clone());
    data.catalog_trust.snapshot_version = data.catalog_trust.snapshot_version.max(rev);
    data.catalog_trust.timestamp_version = data.catalog_trust.timestamp_version.max(rev);
    let now_s = format_utc_rfc3339_now();
    data.update_events.push(json!({
        "action": "adopted",
        "actor": actor,
        "revision": rev,
        "sha256": export_sha,
        "reason": reason,
        "recorded_at": now_s,
    }));
    LifecycleHubState::append_audit(data, "catalog_adopted", "hub", &format!("rev-{rev}"));

    let inst_ids: Vec<String> = data.installations.keys().cloned().collect();
    let mut plan_outcomes = Vec::new();
    for iid in inst_ids {
        if let Ok(eval) = st.evaluate_and_plan_locked(data, &iid) {
            plan_outcomes.push(json!({"installation_id": iid, "outcome": eval.outcome}));
        }
    }
    Ok((accepted, plan_outcomes))
}

pub fn provision_from_release_catalog(
    st: &LifecycleHubState,
    data: &mut PersistedLifecycleHubData,
    endpoint: &str,
    catalog_doc: &Value,
    body: &Map<String, Value>,
) -> Result<Value, HubError> {
    let inst_id = body.get("installation_id").and_then(Value::as_str).unwrap_or("").trim();
    if !is_valid_installation_id(inst_id) {
        return Err(HubError::unprocessable("release_hub_provision_invalid"));
    }
    let rel_id = body.get("release_id").and_then(Value::as_str).unwrap_or("").trim();
    let channel = body.get("channel").and_then(Value::as_str).unwrap_or("DEV").trim();
    let region = body.get("region").and_then(Value::as_str).unwrap_or("koreacentral").trim();
    let releases = catalog_doc.get("releases").and_then(Value::as_array).ok_or_else(|| HubError::conflict("release_not_found"))?;
    let rel = releases
        .iter()
        .find(|r| r.get("id").and_then(Value::as_str) == Some(rel_id))
        .ok_or_else(|| HubError::conflict("release_not_found"))?;
    if rel.get("state").and_then(Value::as_str) == Some("recalled") {
        return Err(HubError::conflict("release_recalled"));
    }
    let now_s = format_utc_rfc3339_now();
    if !data.installations.contains_key(inst_id) {
        let cfg_dig = sha256_hex(format!("cfg:{inst_id}:{rel_id}").as_bytes());
        let set_dig = compute_settings_digest(None, &[], 60);
        data.installations.insert(inst_id.to_string(), InstallationRecord {
            installation_id: inst_id.to_string(),
            enrollment: String::from("enrolled"),
            installation_key_id: sha256_hex(inst_id.as_bytes())[..16].to_string(),
            channel: channel.to_string(),
            version_range: String::from("*"),
            region: region.to_string(),
            allowed_regions: vec![region.to_string()],
            windows: Vec::new(),
            plan_duration_minutes: 60,
            product: None,
            settings_digest: set_dig,
            configuration_digest: cfg_dig,
            reported_at: now_s.clone(),
            schema_revision: 1,
            current_release: None,
            health: Some(String::from("unknown")),
            entities: vec![EntityRecord {
                entity_id: format!("{inst_id}-core"),
                kind: String::from("application"),
                managed: true,
                ownership_gap: None,
                release_id: None,
                health: Some(String::from("unknown")),
            }],
            suppressions: Vec::new(),
            last_evaluation: None,
            plan_sequence: 0,
        });
    }
    let accepted_rel = AcceptedCatalogRelease {
        release_id: rel_id.to_string(),
        digest: rel.get("digest").and_then(Value::as_str).unwrap_or("").to_string(),
        source_commit: String::new(),
        platform_tag: String::new(),
        channels: vec![channel.to_string()],
        schema_target: Some(1),
        schema_range: None,
        images: Vec::new(),
        recall_notices: Vec::new(),
        recalled: false,
    };
    let cat = data.accepted_catalog.get_or_insert_with(|| AcceptedCatalogState {
        revision: catalog_doc.get("revision").and_then(Value::as_u64).unwrap_or(1),
        sha256: catalog_doc.get("export_sha256").and_then(Value::as_str).unwrap_or("").to_string(),
        expires_at: catalog_doc.get("expires_at").and_then(Value::as_str).unwrap_or(&now_s).to_string(),
        releases: Vec::new(),
        channels: BTreeMap::new(),
    });
    if !cat.releases.iter().any(|r| r.release_id == rel_id) {
        cat.releases.push(accepted_rel);
    }
    let ch_list = cat.channels.entry(channel.to_string()).or_default();
    if !ch_list.contains(&rel_id.to_string()) {
        ch_list.push(rel_id.to_string());
    }
    let summary = extract_release_stencil_summary(rel);
    let eval = st.evaluate_and_plan_locked(data, inst_id)?;
    LifecycleHubState::append_audit(data, "release_hub_provision", inst_id, rel_id);
    Ok(json!({
        "installation_id": inst_id,
        "release_id": rel_id,
        "channel": channel,
        "endpoint": endpoint,
        "plan_id": eval.plan_id,
        "outcome": eval.outcome,
        "stencil_id": summary.get("stencil_id").cloned().unwrap_or(Value::Null),
        "enabled_workloads": summary.get("enabled_workloads").cloned().unwrap_or_else(|| json!([])),
        "enabled_panel_ids": summary.get("enabled_panel_ids").cloned().unwrap_or_else(|| json!([])),
        "enabled_panel_count": summary.get("enabled_panel_count").and_then(Value::as_u64).unwrap_or(0),
        "component_digests": summary.get("component_digests").cloned().unwrap_or_else(|| json!({})),
        "effect_verified": false,
    }))
}

pub async fn fetch_and_verify_tuf_metadata(
    endpoint: &str,
    pinned_pk: Option<&str>,
    trust: &crate::hub_state::CatalogTrustState,
) -> Option<Value> {
    let (status, _, bytes) = fetch_http_get_bounded(&format!("{endpoint}/v1/catalog/metadata"), MAX_CATALOG_BYTES).await.ok()?;
    if status != 200 { return None; }
    let doc: Value = serde_json::from_slice(&bytes).ok()?;
    let root_signed = doc.get("root").and_then(|r| r.get("signed"))?;
    let snap_signed = doc.get("snapshot").and_then(|r| r.get("signed"))?;
    let ts_signed = doc.get("timestamp").and_then(|r| r.get("signed"))?;
    let tgt_signed = doc.get("targets").and_then(|r| r.get("signed"))?;
    let pk = pinned_pk.or_else(|| root_signed.get("public_key_b64").and_then(Value::as_str))?;

    let check_role = |role_name: &str| -> bool {
        let Some(role) = doc.get(role_name) else { return false; };
        let Some(signed) = role.get("signed") else { return false; };
        let Some(sig) = role.get("signature").and_then(Value::as_str) else { return false; };
        LifecycleHubState::verify_ed25519_b64(pk, &crate::hub_state::canonical_json_bytes(signed), sig)
    };
    let sigs_ok = check_role("root") && check_role("targets") && check_role("snapshot") && check_role("timestamp");
    let root_ver = root_signed.get("version").and_then(Value::as_u64).unwrap_or(0);
    let snap_ver = snap_signed.get("version").and_then(Value::as_u64).unwrap_or(0);
    let ts_ver = ts_signed.get("version").and_then(Value::as_u64).unwrap_or(0);
    let max_recall = tgt_signed.get("max_recall_sequence").and_then(Value::as_u64).unwrap_or(0);
    let floor_ok = root_ver >= trust.root_version
        && snap_ver >= trust.snapshot_version
        && ts_ver >= trust.timestamp_version
        && max_recall >= trust.max_recall_sequence;
    let now_s = format_utc_rfc3339_now();
    let root_exp = root_signed.get("expires_at").and_then(Value::as_str).unwrap_or("");
    let snap_exp = snap_signed.get("expires_at").and_then(Value::as_str).unwrap_or("");
    let ts_exp = ts_signed.get("expires_at").and_then(Value::as_str).unwrap_or("");
    let expired = root_exp.is_empty()
        || snap_exp.is_empty()
        || ts_exp.is_empty()
        || root_exp <= now_s.as_str()
        || snap_exp <= now_s.as_str()
        || ts_exp <= now_s.as_str();
    let verified = sigs_ok && floor_ok && !expired;
    let reason = if !sigs_ok {
        "tuf_signature_invalid"
    } else if expired {
        "tuf_metadata_expired"
    } else if !floor_ok {
        "tuf_rollback_detected"
    } else {
        "verified"
    };
    Some(json!({
        "mode": "tuf",
        "verified": verified,
        "reason": reason,
        "root": {"version": root_ver, "expires_at": root_signed.get("expires_at")},
        "snapshot": {"version": snap_ver, "expires_at": snap_signed.get("expires_at")},
        "timestamp": {"version": ts_ver, "expires_at": ts_signed.get("expires_at")},
        "expired": expired,
        "root_rotation": root_ver > trust.root_version && trust.root_version > 0,
        "previous_root_version": trust.root_version,
        "max_recall_sequence": max_recall,
        "allowed_plan_types": ["upgrade"],
        "demote_operator_overrides_to_shadow": false,
    }))
}

#[must_use]
pub fn build_catalog_trust_json(guard: &PersistedLifecycleHubData) -> Value {
    let accepted = guard.accepted_catalog.as_ref();
    let mode = if guard.catalog_trust.trusted_key_id.is_some() {
        "tuf-catalog-roles"
    } else {
        "pinned-export"
    };
    json!({
        "configured": guard.catalog_trust.trusted_key_id.is_some() || guard.catalog_trust.approved_sha256.is_some(),
        "trust": guard.catalog_trust,
        "endpoint": guard.release_connection.endpoint,
        "approved_revision": guard.catalog_trust.approved_revision,
        "approved_sha256": guard.catalog_trust.approved_sha256,
        "minimum_revision": accepted.map_or(guard.catalog_trust.approved_revision, |c| c.revision),
        "accepted_sha256": accepted.map(|c| c.sha256.as_str()),
        "imported": accepted.is_some(),
        "mode": mode,
    })
}

pub fn apply_catalog_trust_approval(
    guard: &mut PersistedLifecycleHubData,
    body: &Map<String, Value>,
    actor: &str,
) -> Result<Value, HubError> {
    let key_id = body.get("key_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let pub_b64 = body.get("public_key_b64").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let sha_pin = body.get("sha256").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let rev_pin = body.get("revision").and_then(Value::as_u64);
    let reason = body.get("reason").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let confirmation = body.get("confirmation").and_then(Value::as_str).unwrap_or("").trim().to_string();

    let is_key_mode = !key_id.is_empty() && !pub_b64.is_empty();
    let is_pin_mode = !sha_pin.is_empty() && rev_pin.is_some();
    if !is_key_mode && !is_pin_mode {
        return Err(HubError::unprocessable("trust_key_invalid"));
    }
    if is_pin_mode {
        let rev = rev_pin.unwrap_or(0);
        let valid_sha = sha_pin.len() == 64 && sha_pin.bytes().all(|b| b.is_ascii_hexdigit());
        if !valid_sha || reason.len() < 3 || confirmation != format!("approve {rev} {sha_pin}") {
            return Err(HubError::unprocessable("trust_pin_confirmation_invalid"));
        }
        if let Some(ref acc) = guard.accepted_catalog {
            if rev < acc.revision {
                return Err(HubError::conflict("trust_pin_revision_rollback"));
            }
        }
        guard.catalog_trust.approved_revision = rev;
        guard.catalog_trust.approved_sha256 = Some(sha_pin.clone());
        guard.catalog_trust.approval_reason = Some(reason);
    }
    if is_key_mode {
        guard.catalog_trust.trusted_key_id = Some(key_id.clone());
        guard.catalog_trust.trusted_public_key_b64 = Some(pub_b64);
        guard.catalog_trust.root_version = guard.catalog_trust.root_version.max(1);
    }
    guard.catalog_trust.approved_by = Some(actor.to_string());
    guard.catalog_trust.approved_at = Some(format_utc_rfc3339_now());
    let subject = if is_key_mode {
        key_id
    } else {
        format!("rev:{}:{}", rev_pin.unwrap_or(0), &sha_pin[..12.min(sha_pin.len())])
    };
    LifecycleHubState::append_audit(guard, "catalog_trust_approved", "hub", &subject);
    Ok(build_catalog_trust_json(guard))
}

pub async fn resolve_catalog_import_bytes(
    st: &LifecycleHubState,
    body: &Map<String, Value>,
) -> Result<(Vec<u8>, String, Option<String>), HubError> {
    let raw_str = body.get("export_raw").and_then(Value::as_str).unwrap_or("");
    if !raw_str.is_empty() {
        let sig = body.get("signature").and_then(Value::as_str).unwrap_or("").to_string();
        let kid = body.get("key_id").and_then(Value::as_str).map(String::from);
        return Ok((raw_str.as_bytes().to_vec(), sig, kid));
    }
    let (endpoint, approved_sha) = st
        .data
        .read()
        .map(|g| (g.release_connection.endpoint.clone(), g.catalog_trust.approved_sha256.clone()))
        .map_err(|_| HubError::unavailable("storage_unavailable"))?;
    let (status, hdrs, bytes) =
        fetch_http_get_bounded(&format!("{endpoint}/v1/catalog/export"), MAX_CATALOG_BYTES).await?;
    if status != 200 {
        return Err(HubError::unavailable("release_hub_export_unavailable"));
    }
    if let Some(expected_sha) = approved_sha {
        if sha256_hex(&bytes) != expected_sha {
            return Err(HubError::conflict("catalog_export_digest_mismatch"));
        }
    }
    let sig = hdrs.get("x-fdai-export-signature").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let kid = hdrs.get("x-fdai-export-key-id").and_then(|v| v.to_str().ok()).map(String::from);
    Ok((bytes, sig, kid))
}

pub fn build_update_status_payload(data: &PersistedLifecycleHubData) -> Value {
    let accepted = data.accepted_catalog.as_ref().map(|c| {
        json!({
            "revision": c.revision,
            "sha256": c.sha256,
            "expires_at": c.expires_at,
            "release_count": c.releases.len(),
        })
    });
    let integrity = json!({
        "mode": "tuf",
        "root_version": data.catalog_trust.root_version,
        "snapshot_version": data.catalog_trust.snapshot_version,
        "snapshot_expires_at": data.accepted_catalog.as_ref().map(|c| c.expires_at.as_str()),
        "timestamp_version": data.catalog_trust.timestamp_version,
        "timestamp_expires_at": data.accepted_catalog.as_ref().map(|c| c.expires_at.as_str()),
        "max_recall_sequence": data.catalog_trust.max_recall_sequence,
        "observed_at": data.catalog_trust.approved_at,
        "last": Value::Null,
    });
    json!({
        "mode": "review",
        "allowed_channels": ["DEV", "RELEASE_CANDIDATE", "RELEASE"],
        "max_new_releases": 25,
        "check_interval_seconds": 300,
        "access": "anonymous",
        "authorization": Value::Null,
        "accepted": accepted,
        "last_check": data.last_update_check,
        "events": data.update_events,
        "integrity": integrity,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_trust_approval_supports_pin_and_key_contracts() {
        let mut data = PersistedLifecycleHubData::fresh(
            String::from("http://127.0.0.1:8022"),
            String::from("test"),
        );
        let sha = "a".repeat(64);
        let mut pin_body = Map::new();
        pin_body.insert(String::from("revision"), json!(3));
        pin_body.insert(String::from("sha256"), json!(sha));
        pin_body.insert(String::from("reason"), json!("Verified out of band"));
        pin_body.insert(String::from("confirmation"), json!(format!("approve 3 {}", "a".repeat(64))));

        let approved = apply_catalog_trust_approval(&mut data, &pin_body, "operator@example.com").unwrap();
        assert_eq!(approved["approved_revision"], 3);
        assert_eq!(approved["approved_sha256"], "a".repeat(64));
        assert_eq!(approved["configured"], true);
        assert_eq!(approved["imported"], false);

        pin_body.insert(String::from("confirmation"), json!("wrong"));
        assert!(apply_catalog_trust_approval(&mut data, &pin_body, "operator@example.com").is_err());
    }
}
