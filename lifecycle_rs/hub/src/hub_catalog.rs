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
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::ServiceHttpConnector;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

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

#[derive(Clone)]
struct CachedHttpGetEntry {
    etag: String,
    headers: HeaderMap,
    body: Vec<u8>,
}

const MAX_HTTP_ETAG_CACHE_ENTRIES: usize = 64;

static SHARED_RELEASE_HUB_CLIENT: OnceLock<Client<ServiceHttpConnector, Full<Bytes>>> = OnceLock::new();
static HTTP_ETAG_CACHE: OnceLock<RwLock<BTreeMap<String, CachedHttpGetEntry>>> = OnceLock::new();

fn shared_release_hub_client() -> &'static Client<ServiceHttpConnector, Full<Bytes>> {
    SHARED_RELEASE_HUB_CLIENT.get_or_init(|| {
        fdai_http_runtime::build_service_http_client::<Full<Bytes>>(
            Duration::from_secs(5),
            8,
            Duration::from_secs(90),
        )
    })
}

fn http_etag_cache() -> &'static RwLock<BTreeMap<String, CachedHttpGetEntry>> {
    HTTP_ETAG_CACHE.get_or_init(|| RwLock::new(BTreeMap::new()))
}

pub async fn fetch_http_get_bounded(url: &str, max_bytes: usize) -> Result<(u16, HeaderMap, Vec<u8>), HubError> {
    crate::hub_security_helpers::validate_outbound_url_ssrf(url).await?;
    let client = shared_release_hub_client();
    let bearer = if crate::hub_security_helpers::should_attach_release_hub_bearer(url) {
        std::env::var("FDAI_RELEASE_HUB_BEARER_TOKEN")
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && !t.bytes().any(|b| b < 32 || b == 127))
    } else {
        None
    };
    let cache_key = match bearer.as_deref() {
        Some(tok) => format!("{url}|{}", sha256_hex(tok.as_bytes())),
        None => url.to_string(),
    };
    let cached_entry = http_etag_cache()
        .read()
        .ok()
        .and_then(|g| g.get(&cache_key).cloned());
    let mut builder = HyperRequest::builder()
        .method("GET")
        .uri(url)
        .header("accept", "application/json")
        .header("accept-encoding", "gzip")
        .header("user-agent", "fdai-lifecycle-hub/1.0");
    if let Some(ref entry) = cached_entry {
        builder = builder.header("if-none-match", &entry.etag);
    }
    if let Some(ref trimmed) = bearer {
        builder = builder.header("authorization", format!("Bearer {trimmed}"));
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
    if status == 304 {
        if let Some(entry) = cached_entry {
            if entry.body.len() <= max_bytes {
                let mut merged = entry.headers;
                for (k, v) in resp.headers() {
                    if !matches!(k.as_str(), "content-length" | "content-encoding") {
                        merged.insert(k.clone(), v.clone());
                    }
                }
                return Ok((200, merged, entry.body));
            }
        }
    }
    if (300..400).contains(&status) && status != 304 {
        return Err(HubError::unavailable("release_hub_redirect_blocked"));
    }
    let mut headers = resp.headers().clone();
    let is_gzip = headers
        .get("content-encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|p| p.trim().eq_ignore_ascii_case("gzip")));
    let limited = Limited::new(resp.into_body(), max_bytes);
    let collected = tokio::time::timeout(Duration::from_secs(5), limited.collect())
        .await
        .map_err(|_| HubError::unavailable("release_hub_timeout"))?
        .map_err(|_| HubError::unavailable("release_hub_response_too_large"))?;
    let raw_bytes = collected.to_bytes().to_vec();
    let bytes = if is_gzip {
        headers.remove("content-encoding");
        headers.remove("content-length");
        fdai_http_runtime::gunzip_bytes_bounded(&raw_bytes, max_bytes)
            .map_err(|_| HubError::unavailable("release_hub_response_too_large"))?
    } else {
        raw_bytes
    };
    if status == 200 && bytes.len() <= MAX_CATALOG_BYTES {
        if let Some(etag) = headers
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .map(str::to_string)
        {
            if let Ok(mut guard) = http_etag_cache().write() {
                if guard.len() >= MAX_HTTP_ETAG_CACHE_ENTRIES && !guard.contains_key(&cache_key) {
                    if let Some(first_key) = guard.keys().next().cloned() {
                        guard.remove(&first_key);
                    }
                }
                guard.insert(
                    cache_key,
                    CachedHttpGetEntry {
                        etag,
                        headers: headers.clone(),
                        body: bytes.clone(),
                    },
                );
            }
        }
    }
    Ok((status, headers, bytes))
}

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
    json!({
        "channels": channels,
        "stencil_id": stencil_id,
        "title": title,
        "title_ko": title_ko,
        "enabled_workloads": enabled_workloads,
        "enabled_panel_count": enabled_panel_count,
        "component_digests": component_digests,
        "digest_verified": digest_verified,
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
    let now_u = crate::hub_state::now_unix_secs();
    let Some(exp_u) = crate::hub_state::parse_rfc3339_to_unix(&expires_at) else {
        return Err(HubError::conflict("catalog_expired"));
    };
    if exp_u <= now_u {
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
    } else {
        let pin_matches = data
            .catalog_trust
            .approved_sha256
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(export_sha.as_str()));
        if !pin_matches {
            return Err(HubError::conflict("catalog_trust_not_configured"));
        }
    }
    if !export_releases_have_valid_digests(&doc) {
        return Err(HubError::unprocessable("invalid_image_digest"));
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
    let channel = body
        .get("channel")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("RELEASE_CANDIDATE");
    if !st.is_channel_allowed(channel) {
        return Err(HubError::new(403, "dev_channel_requires_vendor_key"));
    }
    let region = body.get("region").and_then(Value::as_str).unwrap_or("koreacentral").trim();
    let releases = catalog_doc.get("releases").and_then(Value::as_array).ok_or_else(|| HubError::conflict("release_not_found"))?;
    let rel = releases
        .iter()
        .find(|r| r.get("id").and_then(Value::as_str) == Some(rel_id))
        .ok_or_else(|| HubError::conflict("release_not_found"))?;
    if derive_release_state(rel) == "recalled" {
        return Err(HubError::conflict("release_recalled"));
    }
    let manifest_val = parse_release_manifest_json(rel);
    let (images, component_digests) = extract_manifest_images(&manifest_val);
    let detail = extract_release_detail_summary(rel);
    let source_commit = manifest_val
        .get("source_commit")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let platform_tag = manifest_val
        .get("platform_tag")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let schema_target = manifest_val
        .get("schema_target")
        .and_then(Value::as_u64)
        .or(Some(1));
    let schema_range = manifest_val.get("schema_range").cloned();
    let raw_rel_channels: Vec<String> = rel
        .get("channels")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    if !st.dev_channel_enabled
        && !raw_rel_channels.is_empty()
        && raw_rel_channels.iter().all(|c| c.eq_ignore_ascii_case("DEV"))
    {
        return Err(HubError::new(403, "dev_channel_requires_vendor_key"));
    }
    let rel_channels: Vec<String> = if raw_rel_channels.is_empty() {
        vec![channel.to_string()]
    } else if st.dev_channel_enabled {
        raw_rel_channels
    } else {
        raw_rel_channels
            .into_iter()
            .filter(|c| !c.eq_ignore_ascii_case("DEV"))
            .collect()
    };
    let now_s = format_utc_rfc3339_now();
    if !data.installations.contains_key(inst_id) {
        let cfg_dig = sha256_hex(format!("cfg:{inst_id}:{rel_id}").as_bytes());
        let set_dig = compute_settings_digest(None, &[], 60);
        data.installations.insert(inst_id.to_string(), InstallationRecord {
            installation_id: inst_id.to_string(),
            enrollment: String::from("enrolled"),
            installation_key_id: sha256_hex(inst_id.as_bytes())[..16].to_string(),
            installation_public_key_b64: None,
            channel: channel.to_string(),
            version_range: String::from("*"),
            region: region.to_string(),
            allowed_regions: vec![region.to_string()],
            windows: Vec::new(),
            plan_duration_minutes: 60,
            upgrade_policy: String::from("auto"),
            approved_target_release: None,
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
            console_url: None,
            current_edition: None,
            desired_edition: None,
            approved_target_edition: None,
            allow_trial_watermark_upgrade: false,
            override_maintenance_window: false,
            desired_stencil_panels: Vec::new(),
            database_mode: None,
            entitlement_status: None,
            observed_workloads: vec![
                String::from("core-control-plane"),
                String::from("operator-service"),
                String::from("console-v1"),
            ],
        });
    }
    let accepted_rel = AcceptedCatalogRelease {
        release_id: rel_id.to_string(),
        digest: rel.get("digest").and_then(Value::as_str).unwrap_or("").to_string(),
        source_commit,
        platform_tag,
        channels: rel_channels,
        schema_target,
        schema_range,
        images,
        source_registry: extract_manifest_source_registry(&manifest_val),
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
    if let Some(existing) = cat.releases.iter_mut().find(|r| r.release_id == rel_id) {
        *existing = accepted_rel;
    } else {
        cat.releases.push(accepted_rel);
    }
    let ch_list = cat.channels.entry(channel.to_string()).or_default();
    if !ch_list.contains(&rel_id.to_string()) {
        ch_list.push(rel_id.to_string());
    }
    let eval = st.evaluate_and_plan_locked(data, inst_id)?;
    LifecycleHubState::append_audit(data, "release_hub_provision", inst_id, rel_id);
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

pub async fn fetch_and_verify_tuf_metadata(
    endpoint: &str,
    pinned_pk: Option<&str>,
    trust: &crate::hub_state::CatalogTrustState,
    expected_export_sha256: &str,
    expected_export_revision: u64,
) -> Option<Value> {
    let pk = pinned_pk.map(str::trim).filter(|s| !s.is_empty())?;
    let (status, _, bytes) = fetch_http_get_bounded(&format!("{endpoint}/v1/catalog/metadata"), MAX_CATALOG_BYTES).await.ok()?;
    if status != 200 { return None; }
    let doc: Value = serde_json::from_slice(&bytes).ok()?;
    let root_signed = doc.get("root").and_then(|r| r.get("signed"))?;
    let snap_signed = doc.get("snapshot").and_then(|r| r.get("signed"))?;
    let ts_signed = doc.get("timestamp").and_then(|r| r.get("signed"))?;
    let tgt_signed = doc.get("targets").and_then(|r| r.get("signed"))?;

    let check_role = |role_name: &str| -> bool {
        let Some(role) = doc.get(role_name) else { return false; };
        let Some(signed) = role.get("signed") else { return false; };
        let Some(sig) = role.get("signature").and_then(Value::as_str) else { return false; };
        LifecycleHubState::verify_ed25519_b64(pk, &crate::hub_state::canonical_json_bytes(signed), sig)
    };
    let sigs_ok = check_role("root") && check_role("targets") && check_role("snapshot") && check_role("timestamp");
    let root_ver = root_signed.get("version").and_then(Value::as_u64).unwrap_or(0);
    let tgt_ver = tgt_signed.get("version").and_then(Value::as_u64).unwrap_or(0);
    let snap_ver = snap_signed.get("version").and_then(Value::as_u64).unwrap_or(0);
    let ts_ver = ts_signed.get("version").and_then(Value::as_u64).unwrap_or(0);
    let max_recall = tgt_signed.get("max_recall_sequence").and_then(Value::as_u64).unwrap_or(0);
    let floor_ok = root_ver >= trust.root_version
        && snap_ver >= trust.snapshot_version
        && ts_ver >= trust.timestamp_version
        && max_recall >= trust.max_recall_sequence;
    let now_u = crate::hub_state::now_unix_secs();
    let is_fresh = |signed: &Value| -> bool {
        signed
            .get("expires_at")
            .and_then(Value::as_str)
            .and_then(crate::hub_state::parse_rfc3339_to_unix)
            .is_some_and(|exp_u| exp_u > now_u)
    };
    let expired = !(is_fresh(root_signed)
        && is_fresh(tgt_signed)
        && is_fresh(snap_signed)
        && is_fresh(ts_signed));

    let expected_snap_sha = sha256_hex(&crate::hub_state::canonical_json_bytes(snap_signed));
    let expected_tgt_sha = sha256_hex(&crate::hub_state::canonical_json_bytes(tgt_signed));
    let ts_to_snap_ok = ts_signed.get("snapshot_version").and_then(Value::as_u64) == Some(snap_ver)
        && ts_signed
            .get("snapshot_sha256")
            .and_then(Value::as_str)
            .is_some_and(|h| h.eq_ignore_ascii_case(&expected_snap_sha));
    let snap_to_tgt_ok = snap_signed.get("targets_version").and_then(Value::as_u64) == Some(tgt_ver)
        && snap_signed
            .get("targets_sha256")
            .and_then(Value::as_str)
            .is_some_and(|h| h.eq_ignore_ascii_case(&expected_tgt_sha));
    let chain_ok = ts_to_snap_ok && snap_to_tgt_ok;

    let export_binding_ok = tgt_signed
        .get("export_sha256")
        .and_then(Value::as_str)
        .is_some_and(|h| h.eq_ignore_ascii_case(expected_export_sha256))
        && tgt_ver == expected_export_revision.max(1);

    let verified = sigs_ok && floor_ok && !expired && chain_ok && export_binding_ok;
    let reason = if !sigs_ok {
        "tuf_signature_invalid"
    } else if expired {
        "tuf_metadata_expired"
    } else if !floor_ok {
        "tuf_rollback_detected"
    } else if !chain_ok {
        "tuf_chain_hash_mismatch"
    } else if !export_binding_ok {
        "tuf_export_binding_mismatch"
    } else {
        "verified"
    };
    Some(json!({
        "mode": "tuf",
        "verified": verified,
        "reason": reason,
        "root": {"version": root_ver, "expires_at": root_signed.get("expires_at")},
        "targets": {"version": tgt_ver, "expires_at": tgt_signed.get("expires_at")},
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

        let customer_st = LifecycleHubState::open_ephemeral_with_dev_channel("https://hub.msfdai.com", false);
        let mut customer_data = PersistedLifecycleHubData::fresh(
            String::from("https://hub.msfdai.com"),
            String::from("test"),
        );
        let mut customer_body = Map::new();
        customer_body.insert(String::from("installation_id"), json!("inst-demo"));
        customer_body.insert(String::from("release_id"), json!("0.5.0"));
        customer_body.insert(String::from("channel"), json!("DEV"));
        let dev_err = provision_from_release_catalog(
            &customer_st,
            &mut customer_data,
            "https://hub.msfdai.com",
            &export_doc,
            &customer_body,
        )
        .expect_err("customer mode must reject DEV provision");
        assert_eq!(dev_err.status, 403);
        assert_eq!(dev_err.code, "dev_channel_requires_vendor_key");

        let st = LifecycleHubState::open_ephemeral_with_dev_channel("https://hub.msfdai.com", true);
        let mut data = PersistedLifecycleHubData::fresh(
            String::from("https://hub.msfdai.com"),
            String::from("test"),
        );
        let mut body = Map::new();
        body.insert(String::from("installation_id"), json!("inst-demo"));
        body.insert(String::from("release_id"), json!("0.5.0"));
        body.insert(String::from("channel"), json!("DEV"));
        let receipt = provision_from_release_catalog(&st, &mut data, "https://hub.msfdai.com", &export_doc, &body)
            .expect("provision succeeds from public export");
        assert_eq!(receipt["stencil_id"], "lite-observe-alert");
        assert_eq!(receipt["digest_verified"], true);
        assert_eq!(receipt["component_digests"]["operator-service"], dg_op);
        assert_eq!(receipt["enabled_panel_count"], 5);
        let accepted = data.accepted_catalog.as_ref().expect("accepted catalog populated");
        assert_eq!(accepted.releases[0].images.len(), 2, "must preserve build image digests");
        assert_eq!(accepted.releases[0].source_commit, "deadbeef");

        // Recalled release via recalled_at must fail closed even without explicit state field.
        let mut recalled_doc = export_doc.clone();
        recalled_doc["releases"][0]["recalled_at"] = json!("2026-12-14T01:00:00Z");
        let err = provision_from_release_catalog(&st, &mut data, "https://hub.msfdai.com", &recalled_doc, &body)
            .expect_err("recalled release must be rejected");
        assert_eq!(err.code, "release_recalled");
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
