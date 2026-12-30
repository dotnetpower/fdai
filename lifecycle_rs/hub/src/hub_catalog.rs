// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Lifecycle Hub live Release Hub integration, TUF/Ed25519 catalog adoption, local channels, and governance sub-APIs.

use crate::hub_state::{
    is_valid_installation_id, sha256_hex,
    AcceptedCatalogRelease, AcceptedCatalogState, HubError,
    LifecycleHubState, PersistedLifecycleHubData, MAX_CATALOG_BYTES,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;

fn channel_order_rank(channel: &str) -> (usize, &str) {
    let rank = match channel {
        "DEV" => 0,
        "RELEASE_CANDIDATE" => 1,
        "RELEASE" => 2,
        _ => 3,
    };
    (rank, channel)
}

/// Sort release channels in canonical promotion ring order (DEV -> RELEASE_CANDIDATE -> RELEASE, then alphabetical).
pub fn sort_channels_in_place(channels: &mut Vec<String>) {
    channels.sort_by(|a, b| channel_order_rank(a).cmp(&channel_order_rank(b)));
    channels.dedup();
}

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
    } else {
        if port_opt.is_some_and(|p| p != 443) {
            return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
        }
        if !std::env::var("FDAI_ALLOW_PRIVATE_RELEASE_HUB_HTTPS")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        {
            crate::hub_security_helpers::validate_https_host_not_private_literal(&host_lower)?;
        }
    }
    let canon_host = if host_lower.contains(':') { format!("[{host_lower}]") } else { host_lower };
    let default_port = if scheme == "http" { 80 } else { 443 };
    let norm = match port_opt {
        Some(p) if p != default_port => format!("{scheme}://{canon_host}:{p}"),
        _ => format!("{scheme}://{canon_host}"),
    };
    Ok(norm)
}

pub use crate::hub_outbound_http::fetch_http_get_bounded;

pub(crate) fn is_valid_sha256_digest(raw: &str) -> bool {
    let Some(hex) = raw.strip_prefix("sha256:") else {
        return false;
    };
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_release_manifest_json(item: &Value) -> Value {
    match item.get("manifest") {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({})),
        Some(Value::Object(_)) => item.get("manifest").cloned().unwrap_or_else(|| json!({})),
        _ => json!({}),
    }
}

fn derive_release_state(item: &Value) -> &'static str {
    if item.get("recalled_at").is_some_and(|v| !v.is_null()) {
        return "recalled";
    }
    if let Some(st) = item.get("state").and_then(Value::as_str) {
        return match st {
            "recalled" => "recalled",
            "published" => "published",
            _ => "draft",
        };
    }
    if item.get("published_at").is_some_and(|v| !v.is_null())
        || item.get("signature").is_some_and(|v| !v.is_null())
    {
        "published"
    } else {
        "draft"
    }
}

pub fn extract_manifest_images(manifest_val: &Value) -> (Vec<Value>, BTreeMap<String, String>) {
    let mut images = Vec::new();
    let mut digests = BTreeMap::new();
    if let Some(img_obj) = manifest_val.get("images").and_then(Value::as_object) {
        for (comp, val) in img_obj {
            if let Some(dgs) = val.as_str() {
                let clean = dgs.trim();
                if !clean.is_empty() {
                    digests.insert(comp.clone(), clean.to_string());
                    images.push(json!({"section": "workloads", "component": comp, "image_digest": clean}));
                }
            } else if let Some(entry_obj) = val.as_object() {
                let dg = entry_obj
                    .get("image_digest")
                    .or_else(|| entry_obj.get("digest"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if !dg.is_empty() {
                    digests.insert(comp.clone(), dg.to_string());
                    let mut entry = json!({"section": "workloads", "component": comp, "image_digest": dg});
                    if let Some(img_ref) = entry_obj.get("image_ref").and_then(Value::as_str) {
                        entry["image_ref"] = json!(img_ref);
                    }
                    images.push(entry);
                }
            }
        }
    } else if let Some(img_arr) = manifest_val.get("images").and_then(Value::as_array) {
        for entry in img_arr {
            let Some(comp) = entry.get("component").and_then(Value::as_str) else { continue; };
            let Some(dg) = entry
                .get("image_digest")
                .or_else(|| entry.get("digest"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let clean = dg.trim();
            if !clean.is_empty() {
                digests.insert(comp.to_string(), clean.to_string());
                images.push(entry.clone());
            }
        }
    }
    (images, digests)
}

pub fn extract_release_detail_summary(item: &Value) -> Value {
    let manifest_val = parse_release_manifest_json(item);
    let (_, component_digests) = extract_manifest_images(&manifest_val);
    let digest_verified = !component_digests.is_empty()
        && component_digests.values().all(|d| is_valid_sha256_digest(d));
    let mut channels: Vec<String> = item
        .get("channels")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    sort_channels_in_place(&mut channels);
    let stencil_obj = manifest_val.get("stencil").and_then(Value::as_object);
    let ff_obj = manifest_val.get("feature_flags").and_then(Value::as_object);
    let stencil_id = stencil_obj
        .and_then(|s| s.get("stencil_id"))
        .or_else(|| ff_obj.and_then(|f| f.get("stencil_id")))
        .or_else(|| manifest_val.get("stencil_id"))
        .and_then(Value::as_str)
        .map(String::from);
    let title = stencil_obj
        .and_then(|s| s.get("title"))
        .and_then(Value::as_str)
        .or_else(|| item.get("label").and_then(Value::as_str))
        .map(String::from);
    let title_ko = stencil_obj
        .and_then(|s| s.get("title_ko"))
        .and_then(Value::as_str)
        .map(String::from);
    let enabled_workloads: Vec<String> = stencil_obj
        .and_then(|s| s.get("enabled_workloads"))
        .or_else(|| ff_obj.and_then(|f| f.get("enabled_workloads")))
        .or_else(|| manifest_val.pointer("/distributions/oci/workloads"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_else(|| component_digests.keys().cloned().collect());
    let enabled_panel_count = stencil_obj
        .and_then(|s| s.get("enabled_panel_ids"))
        .or_else(|| ff_obj.and_then(|f| f.get("enabled_panel_ids")))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let source_registry = extract_manifest_source_registry(&manifest_val);
    let prebuilt_ready = source_registry.is_some();
    json!({
        "channels": channels,
        "stencil_id": stencil_id,
        "title": title,
        "title_ko": title_ko,
        "enabled_workloads": enabled_workloads,
        "enabled_panel_count": enabled_panel_count,
        "component_digests": component_digests,
        "digest_verified": digest_verified,
        "source_registry": source_registry,
        "prebuilt_ready": prebuilt_ready,
        "source_commit": manifest_val.get("source_commit").and_then(Value::as_str).unwrap_or(""),
        "platform_tag": manifest_val.get("platform_tag").and_then(Value::as_str).unwrap_or(""),
    })
}

pub fn build_release_hub_preview_from_doc(
    endpoint: &str,
    doc: &Value,
    enrolled_installations: &[String],
    allow_dev: bool,
) -> Value {
    let base = endpoint.trim_end_matches('/');
    let raw_releases = doc.get("releases").and_then(Value::as_array);
    let mut normalized_releases = Vec::new();
    let mut release_details = Map::new();
    let mut filtered_channels = Map::new();
    if let Some(ch_obj) = doc.get("channels").and_then(Value::as_object) {
        for (ch, ids) in ch_obj {
            if !allow_dev && ch.eq_ignore_ascii_case("DEV") {
                continue;
            }
            if let Some(arr) = ids.as_array() {
                let mut sorted_ids: Vec<String> = arr.iter().filter_map(Value::as_str).map(String::from).collect();
                sorted_ids.sort_by(|a, b| crate::hub_state::compare_semver(b, a));
                filtered_channels.insert(ch.clone(), json!(sorted_ids));
            } else {
                filtered_channels.insert(ch.clone(), ids.clone());
            }
        }
    }
    if let Some(arr) = raw_releases {
        for rel in arr {
            let mut detail = extract_release_detail_summary(rel);
            let mut chs: Vec<String> = detail
                .get("channels")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|c| allow_dev || !c.eq_ignore_ascii_case("DEV"))
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            sort_channels_in_place(&mut chs);
            let had_any_channel = rel
                .get("channels")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty());
            if !allow_dev && had_any_channel && chs.is_empty() {
                continue;
            }
            if let Some(d_obj) = detail.as_object_mut() {
                d_obj.insert(String::from("channels"), json!(chs));
            }
            let mut item = rel.clone();
            let state = derive_release_state(rel);
            if let Some(obj) = item.as_object_mut() {
                obj.insert(String::from("state"), Value::String(String::from(state)));
                obj.insert(String::from("channels"), json!(chs));
            }
            if let Some(id) = rel.get("id").and_then(Value::as_str) {
                release_details.insert(id.to_string(), detail);
            }
            normalized_releases.push(item);
        }
    }
    normalized_releases.sort_by(|a, b| {
        let a_id = a.get("id").and_then(Value::as_str).unwrap_or("");
        let b_id = b.get("id").and_then(Value::as_str).unwrap_or("");
        crate::hub_state::compare_semver(b_id, a_id)
    });
    let release_count = normalized_releases.len();
    let now_s = format_utc_rfc3339_now();
    let expired = doc
        .get("expired")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            doc.get("expires_at")
                .and_then(Value::as_str)
                .is_some_and(|exp| !exp.is_empty() && exp <= now_s.as_str())
        });
    let allowed_channels: &[&str] = if allow_dev {
        &["DEV", "RELEASE_CANDIDATE", "RELEASE"]
    } else {
        &["RELEASE_CANDIDATE", "RELEASE"]
    };
    json!({
        "reachable": true,
        "trusted": false,
        "build_verification": "not-performed",
        "mode": doc.get("mode").and_then(Value::as_str).unwrap_or("remote"),
        "dev_channel_enabled": allow_dev,
        "allowed_channels": allowed_channels,
        "endpoint": base,
        "revision": doc.get("revision").and_then(Value::as_u64).unwrap_or(0),
        "updated_at": doc.get("updated_at"),
        "expires_at": doc.get("expires_at"),
        "expired": expired,
        "key_id": doc.get("key_id"),
        "public_key_b64": doc.get("public_key_b64"),
        "export_sha256": doc.get("export_sha256"),
        "release_count": release_count,
        "releases": normalized_releases,
        "release_details": Value::Object(release_details),
        "channels": Value::Object(filtered_channels),
        "enrolled_installations": enrolled_installations,
    })
}

async fn probe_release_hub_installer_binaries(base: &str) -> bool {
    let manifest_url = format!("{base}/v1/downloads/manifest");
    let Ok((200, _, bytes)) = fetch_http_get_bounded(&manifest_url, 256 * 1024).await else {
        return false;
    };
    let Ok(doc) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    doc.get("binaries")
        .and_then(Value::as_array)
        .is_some_and(|bins| {
            bins.iter().any(|entry| {
                entry.get("tool").and_then(Value::as_str) == Some("fdai-hub")
                    && entry.get("available").and_then(Value::as_bool) == Some(true)
            })
        })
}

pub async fn fetch_release_hub_catalog_preview(
    endpoint: &str,
    enrolled_installations: &[String],
    allow_dev: bool,
) -> Value {
    let base = endpoint.trim_end_matches('/');
    // Prefer the public read-only catalog export so Entra-protected Release Hubs work without
    // operator credentials; fall back to /v1/catalog for legacy local endpoints that omit export.
    let export_url = format!("{base}/v1/catalog/export");
    let (primary, binaries_available) = tokio::join!(
        fetch_http_get_bounded(&export_url, MAX_CATALOG_BYTES),
        probe_release_hub_installer_binaries(base),
    );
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
    let allowed_channels: &[&str] = if allow_dev {
        &["DEV", "RELEASE_CANDIDATE", "RELEASE"]
    } else {
        &["RELEASE_CANDIDATE", "RELEASE"]
    };
    match fetched {
        Ok((200, bytes)) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(doc) => {
                let mut preview = build_release_hub_preview_from_doc(base, &doc, enrolled_installations, allow_dev);
                if let Some(obj) = preview.as_object_mut() {
                    obj.insert(
                        String::from("installer_binaries_available"),
                        Value::Bool(binaries_available),
                    );
                }
                preview
            }
            Err(_) => json!({
                "reachable": false,
                "trusted": false,
                "build_verification": "not-performed",
                "dev_channel_enabled": allow_dev,
                "allowed_channels": allowed_channels,
                "endpoint": base,
                "revision": 0,
                "expired": false,
                "release_count": 0,
                "releases": [],
                "release_details": {},
                "error": "invalid_release_hub_catalog",
                "enrolled_installations": enrolled_installations,
            }),
        },
        Ok((status, _)) => json!({
            "reachable": false,
            "trusted": false,
            "build_verification": "not-performed",
            "dev_channel_enabled": allow_dev,
            "allowed_channels": allowed_channels,
            "endpoint": base,
            "revision": 0,
            "expired": false,
            "release_count": 0,
            "releases": [],
            "release_details": {},
            "error": format!("release_hub_http_{status}"),
            "enrolled_installations": enrolled_installations,
        }),
        Err(e) => json!({
            "reachable": false,
            "trusted": false,
            "build_verification": "not-performed",
            "dev_channel_enabled": allow_dev,
            "allowed_channels": allowed_channels,
            "endpoint": base,
            "revision": 0,
            "expired": false,
            "release_count": 0,
            "releases": [],
            "release_details": {},
            "error": e.code,
            "enrolled_installations": enrolled_installations,
        }),
    }
}

pub fn extract_manifest_source_registry(manifest_val: &Value) -> Option<String> {
    let raw = manifest_val
        .pointer("/distributions/oci/registry")
        .or_else(|| manifest_val.pointer("/distributions/oci/source_acr"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            manifest_val
                .get("images")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter().find_map(|img| {
                        let r = img.get("image_ref").and_then(Value::as_str)?.trim();
                        let host = r.split('/').next()?;
                        (host.contains('.') && !host.contains('@')).then_some(host)
                    })
                })
        })?;
    let host = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
        .unwrap_or(raw)
        .split('/')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if host.contains('.')
        && host.len() <= 253
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
    {
        Some(host)
    } else {
        None
    }
}

pub fn export_releases_have_valid_digests(export_doc: &Value) -> bool {
    let Some(arr) = export_doc.get("releases").and_then(Value::as_array) else {
        return true;
    };
    for item in arr {
        let manifest_val = parse_release_manifest_json(item);
        let (images, _) = extract_manifest_images(&manifest_val);
        for img in &images {
            let dg = img
                .get("image_digest")
                .or_else(|| img.get("digest"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if !is_valid_sha256_digest(dg) {
                return false;
            }
        }
    }
    true
}

pub fn parse_export_releases(export_doc: &Value) -> Vec<AcceptedCatalogRelease> {
    let mut out = Vec::new();
    let Some(arr) = export_doc.get("releases").and_then(Value::as_array) else { return out; };
    for item in arr {
        let Some(id) = item.get("id").and_then(Value::as_str) else { continue; };
        let digest = item.get("digest").and_then(Value::as_str).unwrap_or("").to_string();
        let mut channels: Vec<String> = item.get("channels").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        sort_channels_in_place(&mut channels);
        let recalled = derive_release_state(item) == "recalled";
        let manifest_val = parse_release_manifest_json(item);
        let source_commit = manifest_val.get("source_commit").and_then(Value::as_str).unwrap_or("").to_string();
        let platform_tag = manifest_val.get("platform_tag").and_then(Value::as_str).unwrap_or("").to_string();
        let schema_target = manifest_val.get("schema_target").and_then(Value::as_u64);
        let schema_range = manifest_val.get("schema_range").cloned();
        let source_registry = extract_manifest_source_registry(&manifest_val);
        let (raw_images, _) = extract_manifest_images(&manifest_val);
        let images: Vec<Value> = raw_images
            .into_iter()
            .filter(|img| {
                img.get("image_digest")
                    .or_else(|| img.get("digest"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .is_some_and(is_valid_sha256_digest)
            })
            .collect();
        out.push(AcceptedCatalogRelease {
            release_id: id.to_string(),
            digest,
            source_commit,
            platform_tag,
            channels,
            schema_target,
            schema_range,
            images,
            source_registry,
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
    let mut next_channel_keys: Vec<&String> = next_channels.keys().collect();
    next_channel_keys.sort_by(|a, b| channel_order_rank(a).cmp(&channel_order_rank(b)));
    for ch in next_channel_keys {
        let Some(ids) = next_channels.get(ch) else { continue; };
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
        let mut cur_channel_keys: Vec<&String> = cm.keys().collect();
        cur_channel_keys.sort_by(|a, b| channel_order_rank(a).cmp(&channel_order_rank(b)));
        for ch in cur_channel_keys {
            let Some(old_ids) = cm.get(ch) else { continue; };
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
    let mut new_recalls = Vec::new();
    let mut lifted_recalls = Vec::new();
    let cur_max_schema = current
        .map(|c| c.releases.iter().filter_map(|r| r.schema_target).max().unwrap_or(0))
        .unwrap_or(0);
    let next_max_schema = next_releases.iter().filter_map(|r| r.schema_target).max().unwrap_or(0);
    let schema_widened = current.is_some() && next_max_schema > cur_max_schema;
    for (id, rel) in &next_map {
        let was_recalled = cur_map.get(id).is_some_and(|old| old.recalled);
        if rel.recalled && !was_recalled {
            new_recalls.push(Value::String((*id).to_string()));
        } else if !rel.recalled && was_recalled {
            lifted_recalls.push(Value::String((*id).to_string()));
        }
    }
    json!({
        "added_releases": added,
        "removed_releases": removed,
        "changed_releases": changed,
        "channel_additions": ch_adds,
        "channel_removals": ch_rems,
        "new_channels": new_chs,
        "new_recalls": new_recalls,
        "lifted_recalls": lifted_recalls,
        "schema_widened": schema_widened,
    })
}

/// Verify (signature/pin, freshness, digests, revision floor, TUF) and adopt a catalog export.
///
/// `tuf_evidence` MUST be supplied (and verified for this exact export) whenever a catalog key
/// is pinned; floors and root keys ratchet only from that evidence (W2-9).
#[allow(clippy::too_many_arguments)]
pub fn adopt_export_into_state(
    st: &LifecycleHubState,
    data: &mut PersistedLifecycleHubData,
    raw_bytes: &[u8],
    sig_b64: &str,
    key_id_hdr: Option<&str>,
    actor: &str,
    reason: &str,
    tuf_evidence: Option<&crate::hub_catalog_tuf::TufEvidence>,
) -> Result<(AcceptedCatalogState, Vec<Value>), HubError> {
    let doc: Value = serde_json::from_slice(raw_bytes).map_err(|_| HubError::unprocessable("invalid_catalog_export"))?;
    let rev = doc.get("revision").and_then(Value::as_u64).ok_or_else(|| HubError::unprocessable("invalid_catalog_export"))?;
    let expires_at = doc.get("expires_at").and_then(Value::as_str).unwrap_or("").to_string();
    let now_u = crate::hub_state::now_unix_secs();
    let Some(exp_u) = crate::hub_state::parse_rfc3339_to_unix(&expires_at) else {
        return Err(HubError::conflict("catalog_expired"));
    };
    if exp_u <= now_u {
        return Err(HubError::conflict("catalog_expired"));
    }
    let export_sha = sha256_hex(raw_bytes);
    crate::hub_catalog_tuf::verify_export_against_trust(&data.catalog_trust, raw_bytes, sig_b64, key_id_hdr)?;
    if !export_releases_have_valid_digests(&doc) {
        return Err(HubError::unprocessable("invalid_image_digest"));
    }
    if let Some(ref cur) = data.accepted_catalog {
        if rev < cur.revision {
            return Err(HubError::conflict("catalog_rollback_blocked"));
        }
        if rev == cur.revision && !cur.sha256.eq_ignore_ascii_case(&export_sha) {
            return Err(HubError::conflict("catalog_revision_reused"));
        }
    }
    crate::hub_catalog_tuf::require_and_ratchet_tuf(&mut data.catalog_trust, tuf_evidence, &export_sha, rev)?;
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

/// `/v1/release-hub/provision` (W2-3): target an *already enrolled* installation at a release
/// from the verified Release Hub export. The export is adopted through
/// [`adopt_export_into_state`] (revision floor, same-revision SHA binding, TUF, recall state) when
/// it differs from the accepted catalog; the installation record is never created here and the
/// signed catalog's channel membership is never mutated.
#[allow(clippy::too_many_arguments)]
pub fn provision_from_release_catalog(
    st: &LifecycleHubState,
    data: &mut PersistedLifecycleHubData,
    endpoint: &str,
    raw_bytes: &[u8],
    sig_b64: &str,
    key_id_hdr: Option<&str>,
    actor: &str,
    body: &Map<String, Value>,
    tuf_evidence: Option<&crate::hub_catalog_tuf::TufEvidence>,
) -> Result<Value, HubError> {
    let inst_id = body.get("installation_id").and_then(Value::as_str).unwrap_or("").trim();
    if !is_valid_installation_id(inst_id) {
        return Err(HubError::unprocessable("release_hub_provision_invalid"));
    }
    let rel_id = body.get("release_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if rel_id.is_empty() {
        return Err(HubError::unprocessable("release_hub_provision_invalid"));
    }
    let Some(inst) = data.installations.get(inst_id) else {
        return Err(HubError::conflict("installation_not_enrolled"));
    };
    if inst.enrollment != "enrolled" {
        return Err(HubError::conflict("installation_not_enrolled"));
    }
    if let Some(ch) = body.get("channel").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        if !st.is_channel_allowed(ch) {
            return Err(HubError::new(403, "dev_channel_requires_vendor_key"));
        }
        if ch != inst.channel {
            return Err(HubError::conflict("installation_channel_mismatch"));
        }
    }
    let catalog_doc: Value = serde_json::from_slice(raw_bytes).map_err(|_| HubError::unavailable("release_hub_invalid_catalog"))?;
    let export_sha = sha256_hex(raw_bytes);
    let already_accepted = data
        .accepted_catalog
        .as_ref()
        .is_some_and(|c| c.sha256.eq_ignore_ascii_case(&export_sha));
    if already_accepted {
        crate::hub_catalog_tuf::verify_export_against_trust(&data.catalog_trust, raw_bytes, sig_b64, key_id_hdr)?;
    } else {
        adopt_export_into_state(st, data, raw_bytes, sig_b64, key_id_hdr, actor, "release-hub-provision", tuf_evidence)?;
    }
    let accepted = data.accepted_catalog.as_ref().ok_or_else(|| HubError::conflict("release_not_found"))?;
    let accepted_rel = accepted
        .releases
        .iter()
        .find(|r| r.release_id == rel_id)
        .ok_or_else(|| HubError::conflict("release_not_found"))?;
    if accepted_rel.recalled {
        return Err(HubError::conflict("release_recalled"));
    }
    if !st.dev_channel_enabled
        && !accepted_rel.channels.is_empty()
        && accepted_rel.channels.iter().all(|c| c.eq_ignore_ascii_case("DEV"))
    {
        return Err(HubError::new(403, "dev_channel_requires_vendor_key"));
    }
    let rel_doc = catalog_doc
        .get("releases")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|r| r.get("id").and_then(Value::as_str) == Some(rel_id.as_str())))
        .cloned()
        .unwrap_or(Value::Null);
    let manifest_val = parse_release_manifest_json(&rel_doc);
    let (_, component_digests) = extract_manifest_images(&manifest_val);
    let detail = extract_release_detail_summary(&rel_doc);
    let channel = data.installations.get(inst_id).map(|i| i.channel.clone()).unwrap_or_default();
    if let Some(inst) = data.installations.get_mut(inst_id) {
        inst.approved_target_release = Some(rel_id.clone());
    }
    let now_s = format_utc_rfc3339_now();
    let eval = st.evaluate_and_plan_locked(data, inst_id)?;
    LifecycleHubState::append_audit(data, "release_hub_provision", inst_id, &format!("{rel_id}:by={actor}"));
    Ok(json!({
        "installation_id": inst_id,
        "release_id": rel_id,
        "channel": channel,
        "endpoint": endpoint,
        "plan_id": eval.plan_id,
        "outcome": eval.outcome,
        "stencil_id": detail["stencil_id"],
        "enabled_workloads": detail["enabled_workloads"],
        "enabled_panel_count": detail["enabled_panel_count"],
        "component_digests": component_digests,
        "digest_verified": detail["digest_verified"],
        "plan_issued_at": now_s,
        "apply_required": true,
        "effect_verified": false,
    }))
}

#[must_use]
pub fn build_catalog_trust_json(guard: &PersistedLifecycleHubData) -> Value {
    use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
    use fdai_http_runtime::base64::Engine as _;

    let accepted = guard.accepted_catalog.as_ref();
    let env_pk = std::env::var("FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let env_key_id = env_pk.as_deref().and_then(|pk| {
        let bytes = B64.decode(pk).ok()?;
        (bytes.len() == 32).then(|| sha256_hex(&bytes)[..16].to_string())
    });
    let env_public_key_configured = env_pk.is_some();
    let builtin_pk = crate::hub_azure_update::official_release_public_key(
        &crate::hub_azure_update::release_hub_url_for_updates(&guard.release_connection.endpoint),
    );
    let builtin_key_id =
        builtin_pk.and_then(|pk| B64.decode(pk).ok()).map(|bytes| sha256_hex(&bytes)[..16].to_string());
    let signing_key_ready = guard.catalog_trust.trusted_public_key_b64.is_some()
        || env_public_key_configured
        || builtin_pk.is_some();
    let mode = if guard.catalog_trust.trusted_key_id.is_some() {
        "tuf-catalog-roles"
    } else {
        "pinned-export"
    };
    json!({
        "configured": guard.catalog_trust.trusted_key_id.is_some() || guard.catalog_trust.approved_sha256.is_some(),
        "trust": guard.catalog_trust,
        "endpoint": guard.release_connection.endpoint,
        "trusted_key_id": guard.catalog_trust.trusted_key_id,
        "trusted_public_key_b64": guard.catalog_trust.trusted_public_key_b64,
        "env_public_key_configured": env_public_key_configured,
        "env_key_id": env_key_id,
        "env_public_key_b64": env_pk,
        "builtin_key_id": builtin_key_id,
        "builtin_public_key_b64": builtin_pk,
        "signing_key_ready": signing_key_ready,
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
        guard.catalog_trust.approval_reason = Some(reason.clone());
    }
    if is_key_mode {
        use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
        use fdai_http_runtime::base64::Engine as _;
        let Ok(pk_bytes) = B64.decode(&pub_b64) else {
            return Err(HubError::unprocessable("trust_key_invalid"));
        };
        if pk_bytes.len() != 32 {
            return Err(HubError::unprocessable("trust_key_invalid"));
        }
        let expected_kid = sha256_hex(&pk_bytes)[..16].to_string();
        let valid_key_id_chars = !key_id.is_empty()
            && key_id.len() <= 64
            && key_id.as_bytes()[0].is_ascii_alphanumeric()
            && key_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        if !valid_key_id_chars {
            return Err(HubError::unprocessable("trust_key_invalid"));
        }
        if !is_pin_mode && !key_id.eq_ignore_ascii_case(&expected_kid) {
            return Err(HubError::unprocessable("trust_key_id_mismatch"));
        }
        let looks_like_hex_fp =
            key_id.len() == 16 && key_id.bytes().all(|b| b.is_ascii_hexdigit());
        if looks_like_hex_fp && !key_id.eq_ignore_ascii_case(&expected_kid) {
            return Err(HubError::unprocessable("trust_key_id_mismatch"));
        }
        let key_confirm_ok = is_pin_mode
            || confirmation == format!("approve-key {key_id}")
            || confirmation == format!("approve {key_id}")
            || confirmation == format!("approve-key {expected_kid}");
        if reason.len() < 3 || !key_confirm_ok {
            return Err(HubError::unprocessable("trust_key_confirmation_invalid"));
        }
        if let Some(ref existing_pk) = guard.catalog_trust.trusted_public_key_b64 {
            if existing_pk != &pub_b64 {
                let replace = body
                    .get("replace_existing")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let prev_ok = body
                    .get("previous_key_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .is_some_and(|pkid| guard.catalog_trust.trusted_key_id.as_deref() == Some(pkid));
                if !(replace && prev_ok) {
                    return Err(HubError::conflict("trust_key_already_pinned"));
                }
            }
        }
        guard.catalog_trust.trusted_key_id = Some(key_id.clone());
        guard.catalog_trust.trusted_public_key_b64 = Some(pub_b64);
        guard.catalog_trust.root_version = guard.catalog_trust.root_version.max(1);
        guard.catalog_trust.approval_reason = Some(reason);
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

pub fn build_update_status_payload(
    data: &PersistedLifecycleHubData,
    dev_channel_enabled: bool,
) -> Value {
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
    let allowed_channels: &[&str] = if dev_channel_enabled {
        &["DEV", "RELEASE_CANDIDATE", "RELEASE"]
    } else {
        &["RELEASE_CANDIDATE", "RELEASE"]
    };
    let poll_secs = std::env::var("FDAI_LIFECYCLE_HUB_AUTO_POLL_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(300);
    json!({
        "mode": "review",
        "dev_channel_enabled": dev_channel_enabled,
        "allowed_channels": allowed_channels,
        "max_new_releases": 25,
        "check_interval_seconds": poll_secs,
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

        // Ed25519 signing public key approval + explicit key rotation
        use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
        use fdai_http_runtime::base64::Engine as _;
        let pk1 = B64.encode([7u8; 32]);
        let kid1 = sha256_hex(&[7u8; 32])[..16].to_string();
        let mut key_body = Map::new();
        key_body.insert(String::from("key_id"), json!(kid1));
        key_body.insert(String::from("public_key_b64"), json!(pk1));
        key_body.insert(String::from("reason"), json!("Verified Release Hub key out of band"));
        key_body.insert(String::from("confirmation"), json!(format!("approve-key {kid1}")));

        let key_approved =
            apply_catalog_trust_approval(&mut data, &key_body, "operator@example.com").unwrap();
        assert_eq!(key_approved["trusted_key_id"], kid1);
        assert_eq!(key_approved["trusted_public_key_b64"], pk1);
        assert_eq!(key_approved["signing_key_ready"], true);
        assert_eq!(key_approved["mode"], "tuf-catalog-roles");

        // Rotating to a new key requires explicit replace_existing + previous_key_id
        let pk2 = B64.encode([9u8; 32]);
        let kid2 = sha256_hex(&[9u8; 32])[..16].to_string();
        let mut rot_body = Map::new();
        rot_body.insert(String::from("key_id"), json!(kid2));
        rot_body.insert(String::from("public_key_b64"), json!(pk2));
        rot_body.insert(String::from("reason"), json!("Scheduled Release Hub key rotation"));
        rot_body.insert(String::from("confirmation"), json!(format!("approve-key {kid2}")));
        assert_eq!(
            apply_catalog_trust_approval(&mut data, &rot_body, "operator@example.com")
                .unwrap_err()
                .code,
            "trust_key_already_pinned"
        );
        rot_body.insert(String::from("replace_existing"), json!(true));
        rot_body.insert(String::from("previous_key_id"), json!(kid1));
        let rotated =
            apply_catalog_trust_approval(&mut data, &rot_body, "operator@example.com").unwrap();
        assert_eq!(rotated["trusted_key_id"], kid2);
        assert_eq!(rotated["trusted_public_key_b64"], pk2);
    }

    #[test]
    fn preview_and_provision_preserve_export_images_digests_and_stencil_summary() {
        let dg_core = format!("sha256:{}", "a".repeat(64));
        let dg_op = format!("sha256:{}", "b".repeat(64));
        let manifest = json!({
            "schema_version": "fdai.application-release.v2",
            "release_id": "0.5.0",
            "source_commit": "deadbeef",
            "platform_tag": "v0.5.0-lite-observe-alert",
            "images": {
                "core-control-plane": dg_core,
                "operator-service": dg_op,
            },
            "stencil": {
                "stencil_id": "lite-observe-alert",
                "title": "Lite Observe & Alert",
                "enabled_workloads": ["core-control-plane", "operator-service"],
                "enabled_panel_ids": ["audit", "dashboard", "live", "rules", "settings-general"],
            }
        });
        let export_doc = json!({
            "schema_version": "fdai.release-catalog-export.v1",
            "revision": 7,
            "updated_at": "2026-12-14T00:00:00Z",
            "expires_at": "2099-12-31T00:00:00Z",
            "key_id": "kid-1",
            "public_key_b64": "pk-1",
            "channels": { "DEV": ["0.5.0"] },
            "releases": [{
                "id": "0.5.0",
                "label": "lite-observe-alert (5 menus, 2 workloads)",
                "digest": "c".repeat(64),
                "signature": "sig-b64",
                "published_at": "2026-12-14T00:00:00Z",
                "recalled_at": null,
                "channels": ["DEV"],
                "manifest": manifest.to_string(),
            }],
        });

        let preview = build_release_hub_preview_from_doc(
            "https://hub.msfdai.com",
            &export_doc,
            &[String::from("inst-demo")],
            true,
        );
        assert_eq!(preview["reachable"], true);
        assert_eq!(preview["dev_channel_enabled"], true);
        assert_eq!(preview["releases"][0]["state"], "published");
        assert_eq!(preview["release_details"]["0.5.0"]["stencil_id"], "lite-observe-alert");
        assert_eq!(preview["release_details"]["0.5.0"]["prebuilt_ready"], false);
        assert_eq!(preview["release_details"]["0.5.0"]["source_registry"], Value::Null);
        assert_eq!(preview["release_details"]["0.5.0"]["enabled_panel_count"], 5);
        assert_eq!(preview["release_details"]["0.5.0"]["digest_verified"], true);
        assert_eq!(preview["release_details"]["0.5.0"]["component_digests"]["core-control-plane"], dg_core);

        // Customer mode (allow_dev = false) hides DEV channel and DEV-only releases.
        let customer_preview = build_release_hub_preview_from_doc(
            "https://hub.msfdai.com",
            &export_doc,
            &[String::from("inst-demo")],
            false,
        );
        assert_eq!(customer_preview["dev_channel_enabled"], false);
        assert_eq!(customer_preview["allowed_channels"], json!(["RELEASE_CANDIDATE", "RELEASE"]));
        assert_eq!(customer_preview["release_count"], 0);
        assert!(customer_preview["channels"].get("DEV").is_none());

        let export_raw = crate::hub_state::canonical_json_bytes(&export_doc);
        let pin_trust = |data: &mut PersistedLifecycleHubData, raw: &[u8]| {
            data.catalog_trust.approved_sha256 = Some(sha256_hex(raw));
            data.catalog_trust.approved_revision = 7;
        };
        let customer_st = LifecycleHubState::open_ephemeral_with_dev_channel("https://hub.msfdai.com", false);
        let mut customer_data = PersistedLifecycleHubData::fresh(
            String::from("https://hub.msfdai.com"),
            String::from("test"),
        );
        pin_trust(&mut customer_data, &export_raw);
        customer_data.installations.insert(String::from("inst-demo"), test_installation("inst-demo", "DEV"));
        let mut customer_body = Map::new();
        customer_body.insert(String::from("installation_id"), json!("inst-demo"));
        customer_body.insert(String::from("release_id"), json!("0.5.0"));
        customer_body.insert(String::from("channel"), json!("DEV"));
        let dev_err = provision_from_release_catalog(
            &customer_st,
            &mut customer_data,
            "https://hub.msfdai.com",
            &export_raw,
            "",
            None,
            "op",
            &customer_body,
            None,
        )
        .expect_err("customer mode must reject DEV provision");
        assert_eq!(dev_err.status, 403);
        assert_eq!(dev_err.code, "dev_channel_requires_vendor_key");

        let st = LifecycleHubState::open_ephemeral_with_dev_channel("https://hub.msfdai.com", true);
        let mut data = PersistedLifecycleHubData::fresh(
            String::from("https://hub.msfdai.com"),
            String::from("test"),
        );
        pin_trust(&mut data, &export_raw);
        let mut body = Map::new();
        body.insert(String::from("installation_id"), json!("inst-demo"));
        body.insert(String::from("release_id"), json!("0.5.0"));
        body.insert(String::from("channel"), json!("DEV"));
        // W2-3: provision never creates installation records.
        let err = provision_from_release_catalog(&st, &mut data, "https://hub.msfdai.com", &export_raw, "", None, "op", &body, None)
            .expect_err("unenrolled installation must be rejected");
        assert_eq!(err.code, "installation_not_enrolled");
        assert!(data.installations.is_empty());
        assert!(data.accepted_catalog.is_none());

        data.installations.insert(String::from("inst-demo"), test_installation("inst-demo", "DEV"));
        let receipt = provision_from_release_catalog(&st, &mut data, "https://hub.msfdai.com", &export_raw, "", None, "op", &body, None)
            .expect("provision succeeds from verified export");
        assert_eq!(receipt["stencil_id"], "lite-observe-alert");
        assert_eq!(receipt["digest_verified"], true);
        assert_eq!(receipt["component_digests"]["operator-service"], dg_op);
        assert_eq!(receipt["enabled_panel_count"], 5);
        let accepted = data.accepted_catalog.as_ref().expect("accepted catalog populated");
        assert_eq!(accepted.revision, 7);
        assert_eq!(accepted.releases[0].images.len(), 2, "must preserve build image digests");
        assert_eq!(accepted.releases[0].source_commit, "deadbeef");
        assert_eq!(
            data.installations.get("inst-demo").and_then(|i| i.approved_target_release.as_deref()),
            Some("0.5.0")
        );

        // Unpinned (tampered) export bytes are rejected.
        let mut tampered = export_doc.clone();
        tampered["revision"] = json!(8);
        let tampered_raw = crate::hub_state::canonical_json_bytes(&tampered);
        let err = provision_from_release_catalog(&st, &mut data, "https://hub.msfdai.com", &tampered_raw, "", None, "op", &body, None)
            .expect_err("unpinned export must be rejected");
        assert_eq!(err.code, "catalog_trust_not_configured");

        // A recalled release (recalled_at) in a newer verified export fails closed.
        let mut recalled_doc = export_doc.clone();
        recalled_doc["revision"] = json!(9);
        recalled_doc["releases"][0]["recalled_at"] = json!("2026-12-14T01:00:00Z");
        let recalled_raw = crate::hub_state::canonical_json_bytes(&recalled_doc);
        pin_trust(&mut data, &recalled_raw);
        let err = provision_from_release_catalog(&st, &mut data, "https://hub.msfdai.com", &recalled_raw, "", None, "op", &body, None)
            .expect_err("recalled release must be rejected");
        assert_eq!(err.code, "release_recalled");

        // Revision floor: an older export (rev 7 < accepted 9) is blocked.
        pin_trust(&mut data, &export_raw);
        let err = provision_from_release_catalog(&st, &mut data, "https://hub.msfdai.com", &export_raw, "", None, "op", &body, None)
            .expect_err("rollback must be rejected");
        assert_eq!(err.code, "catalog_rollback_blocked");
    }

    fn test_installation(inst_id: &str, channel: &str) -> crate::hub_state::InstallationRecord {
        crate::hub_state::InstallationRecord {
            installation_id: inst_id.to_string(),
            enrollment: String::from("enrolled"),
            installation_key_id: String::from("k-test"),
            installation_public_key_b64: None,
            channel: channel.to_string(),
            version_range: String::from("*"),
            region: String::from("koreacentral"),
            allowed_regions: vec![String::from("koreacentral")],
            windows: Vec::new(),
            plan_duration_minutes: 60,
            upgrade_policy: String::from("auto"),
            approved_target_release: None,
            product: None,
            settings_digest: crate::hub_state::compute_settings_digest(None, &[], 60),
            configuration_digest: String::from("cfg"),
            reported_at: String::from("2026-12-14T00:00:00Z"),
            schema_revision: 1,
            current_release: None,
            health: Some(String::from("unknown")),
            entities: vec![crate::hub_state::EntityRecord {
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
            console_url: None,
            current_edition: None,
            desired_edition: None,
            approved_target_edition: None,
            allow_trial_watermark_upgrade: false,
            override_maintenance_window: false,
            desired_stencil_panels: Vec::new(),
            database_mode: None,
            entitlement_status: None,
            observed_workloads: vec![String::from("core-control-plane")],
            applied_command_ids: Vec::new(),
            command_block_reason: None,
        }
    }

    #[test]
    fn canonical_channel_order_is_preserved_in_preview_parse_and_diff() {
        let doc = json!({
            "revision": 9,
            "expires_at": "2099-12-31T00:00:00Z",
            "channels": {
                "RELEASE": [],
                "RELEASE_CANDIDATE": ["0.5.1", "0.5.0"],
                "DEV": ["0.5.0", "0.5.1"],
                "CUSTOM": ["0.5.1"]
            },
            "releases": [{
                "id": "0.5.1",
                "digest": "d".repeat(64),
                "published_at": "2026-12-14T00:00:00Z",
                "channels": ["RELEASE", "CUSTOM", "DEV", "RELEASE_CANDIDATE", "DEV"],
                "manifest": "{}"
            }]
        });
        let preview = build_release_hub_preview_from_doc("https://hub.msfdai.com", &doc, &[], true);
        assert_eq!(
            preview["release_details"]["0.5.1"]["channels"],
            json!(["DEV", "RELEASE_CANDIDATE", "RELEASE", "CUSTOM"])
        );
        let customer_preview = build_release_hub_preview_from_doc("https://hub.msfdai.com", &doc, &[], false);
        assert_eq!(
            customer_preview["release_details"]["0.5.1"]["channels"],
            json!(["RELEASE_CANDIDATE", "RELEASE", "CUSTOM"])
        );
        assert!(customer_preview["channels"].get("DEV").is_none());
        let parsed = parse_export_releases(&doc);
        assert_eq!(parsed[0].channels, vec!["DEV", "RELEASE_CANDIDATE", "RELEASE", "CUSTOM"]);

        let mut next_chs = BTreeMap::new();
        next_chs.insert(String::from("RELEASE"), vec![]);
        next_chs.insert(String::from("RELEASE_CANDIDATE"), vec![String::from("0.5.1")]);
        next_chs.insert(String::from("DEV"), vec![String::from("0.5.1")]);
        let diff = compute_catalog_diff(None, &parsed, &next_chs);
        assert_eq!(diff["new_channels"], json!(["DEV", "RELEASE_CANDIDATE", "RELEASE"]));
        assert_eq!(
            diff["channel_additions"],
            json!([
                {"channel": "DEV", "release_id": "0.5.1"},
                {"channel": "RELEASE_CANDIDATE", "release_id": "0.5.1"}
            ])
        );
    }

    #[test]
    fn dev_channel_detection_follows_integrity_key_and_override() {
        let base = std::env::temp_dir().join(format!("fdai-dev-ch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let sub = base.join("lifecycle_rs/hub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(base.join(".git")).unwrap();

        // Without secrets/integrity-signing-key.pem -> customer mode (RC -> Release only)
        assert!(!crate::hub_state::detect_dev_channel_enabled_with(None, None, &sub));
        // Explicit override can enable DEV
        assert!(crate::hub_state::detect_dev_channel_enabled_with(Some("1"), None, &sub));

        // With secrets/integrity-signing-key.pem -> key-holder mode (DEV -> RC -> Release)
        std::fs::create_dir_all(base.join("secrets")).unwrap();
        let key_file = base.join("secrets/integrity-signing-key.pem");
        std::fs::write(&key_file, "placeholder").unwrap();
        assert!(crate::hub_state::detect_dev_channel_enabled_with(None, None, &sub));
        // Explicit override=0 forces customer mode even when key exists
        assert!(!crate::hub_state::detect_dev_channel_enabled_with(Some("0"), None, &sub));
        // Explicit FDAI_INTEGRITY_KEY path pointing to existing file enables DEV
        assert!(crate::hub_state::detect_dev_channel_enabled_with(
            None,
            Some(key_file.to_str().unwrap()),
            &std::env::temp_dir(),
        ));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn fetch_http_get_bounded_decodes_gzip_and_revalidates_etag_with_304() {
        use fdai_http_runtime::axum::http::{HeaderMap as AxHeaders, StatusCode};
        use fdai_http_runtime::axum::response::Response;
        use fdai_http_runtime::axum::routing::get;
        use fdai_http_runtime::axum::Router;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
            return;
        };
        let Ok(addr) = listener.local_addr() else {
            return;
        };
        let payload = br#"{"schema_version":"fdai.release-catalog-export.v1","revision":7,"releases":["a","b","c","d","e","f","g"]}"#.to_vec();
        let expected = payload.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_srv = Arc::clone(&calls);

        let app = Router::new().route(
            "/v1/catalog/export",
            get(move |hdrs: AxHeaders| {
                let payload = payload.clone();
                let calls_srv = Arc::clone(&calls_srv);
                async move {
                    calls_srv.fetch_add(1, Ordering::Relaxed);
                    let etag = "\"test-etag-rev7\"";
                    if hdrs.get("if-none-match").and_then(|v| v.to_str().ok()) == Some(etag) {
                        return Response::builder()
                            .status(StatusCode::NOT_MODIFIED)
                            .header("etag", etag)
                            .body(fdai_http_runtime::axum::body::Body::empty())
                            .unwrap_or_else(|_| Response::new(fdai_http_runtime::axum::body::Body::empty()));
                    }
                    let wants_gz = fdai_http_runtime::accepts_gzip(&hdrs);
                    let gz = if wants_gz {
                        fdai_http_runtime::gzip_bytes(&payload)
                    } else {
                        None
                    };
                    let mut b = Response::builder()
                        .status(StatusCode::OK)
                        .header("content-type", "application/json")
                        .header("etag", etag)
                        .header("x-fdai-export-signature", "sig-rev7");
                    let body = if let Some(compressed) = gz {
                        b = b.header("content-encoding", "gzip");
                        compressed
                    } else {
                        payload
                    };
                    b.body(fdai_http_runtime::axum::body::Body::from(body))
                        .unwrap_or_else(|_| Response::new(fdai_http_runtime::axum::body::Body::empty()))
                }
            }),
        );
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let url = format!("http://127.0.0.1:{}/v1/catalog/export", addr.port());
        let first = fetch_http_get_bounded(&url, 64 * 1024).await;
        assert!(first.is_ok(), "first fetch failed: {first:?}");
        if let Ok((st1, hdr1, body1)) = first {
            assert_eq!(st1, 200);
            assert_eq!(body1, expected);
            assert_eq!(
                hdr1.get("x-fdai-export-signature").and_then(|v| v.to_str().ok()),
                Some("sig-rev7")
            );
            assert!(hdr1.get("content-encoding").is_none());
        }

        let second = fetch_http_get_bounded(&url, 64 * 1024).await;
        assert!(second.is_ok(), "second fetch failed: {second:?}");
        if let Ok((st2, hdr2, body2)) = second {
            assert_eq!(st2, 200);
            assert_eq!(body2, expected);
            assert_eq!(
                hdr2.get("x-fdai-export-signature").and_then(|v| v.to_str().ok()),
                Some("sig-rev7")
            );
        }
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        srv.abort();
    }
}
