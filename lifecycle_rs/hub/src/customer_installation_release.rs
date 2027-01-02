// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use crate::customer_enrollment::{approved_origin, canonical_report_time};
use crate::hub_catalog::{extract_manifest_images, fetch_http_get_bounded, is_valid_sha256_digest};
use crate::hub_state::{
    compare_semver, now_unix_secs, parse_semver, LifecycleHubState, MAX_CATALOG_BYTES,
};
use fdai_http_runtime::axum::http::HeaderMap;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct InstallRelease {
    release_version: String,
    registry: String,
    source_commit: String,
    images: BTreeMap<String, String>,
}

pub async fn verified_install_release(
    origin: &str,
    channel: &str,
    version: Option<&str>,
) -> Result<InstallRelease, String> {
    let origin = approved_origin(Some(origin))?;
    let key = std::env::var("FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64")
        .map_err(|_| "Configure the independently trusted customer release public key.")?;
    let address = format!("{origin}/v1/catalog/export");
    let query = std::env::var("FDAI_INSTALLATION_STATUS_QUERY").ok().filter(|query| is_status_query(query));
    let with_status = match query {
        Some(query) => fetch_http_get_bounded(&format!("{address}?{query}"), MAX_CATALOG_BYTES).await.ok(),
        None => None,
    };
    // The status of the installation must not cost the list, for example at a proxy that refuses it.
    let (status, headers, raw) = match with_status.filter(|answer| answer.0 == 200) {
        Some(answer) => answer,
        None => fetch_catalog(&address).await.ok_or_else(|| unreachable_catalog(&origin))?,
    };
    if status != 200 {
        return Err("The approved Release Hub didn't return its catalog.".into());
    }
    let mut signatures = headers.get_all("x-fdai-export-signature").iter();
    let signature = signatures
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or("The Release catalog signature is missing.")?;
    if signatures.next().is_some() {
        return Err("The Release catalog signature is ambiguous.".into());
    }
    let registry = std::env::var("FDAI_CUSTOMER_RELEASE_REGISTRY").ok();
    verify_catalog_selection(
        &key,
        signature,
        &raw,
        channel,
        version,
        now_unix_secs(),
        registry.as_deref(),
    )
    .map_err(String::from)
}

/// Reads the list again after a short break: one lost connection must not end an update.
async fn fetch_catalog(address: &str) -> Option<(u16, HeaderMap, Vec<u8>)> {
    for wait_secs in [2, 5] {
        if let Ok(answer) = fetch_http_get_bounded(address, MAX_CATALOG_BYTES).await {
            return Some(answer);
        }
        tokio::time::sleep(std::time::Duration::from_secs(wait_secs)).await;
    }
    fetch_http_get_bounded(address, MAX_CATALOG_BYTES).await.ok()
}

/// Names the address in the words that the update page lists as blocked.
fn unreachable_catalog(origin: &str) -> String {
    let host = origin.strip_prefix("https://").unwrap_or(origin);
    format!("The signed release list could not be read three times: failed to connect to {host}. Allow HTTPS to this address from this computer and try again.")
}

/// What `fdai_installation_status_query` in `az-common.sh` writes, and nothing else, may join the address.
fn is_status_query(query: &str) -> bool {
    let Some((key, code)) = query.strip_prefix("installation=").and_then(|rest| rest.split_once("&status=")) else {
        return false;
    };
    key.len() == 64
        && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && (1..=130).contains(&code.len())
        && code.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'Z' | b'.' | b'-' | b'%'))
}

fn verify_catalog_selection(
    key: &str,
    signature: &str,
    raw: &[u8],
    channel: &str,
    version: Option<&str>,
    now: u64,
    configured_registry: Option<&str>,
) -> Result<InstallRelease, &'static str> {
    if !LifecycleHubState::verify_ed25519_b64(key, raw, signature) {
        return Err("The signed catalog doesn't match the trusted release key.");
    }
    let document: Value =
        serde_json::from_slice(raw).map_err(|_| "Invalid signed Release catalog.")?;
    if document.get("schema_version").and_then(Value::as_str)
        != Some("fdai.release-catalog-export.v1")
        || document
            .get("expires_at")
            .and_then(Value::as_str)
            .and_then(canonical_report_time)
            .is_none_or(|expiry| expiry <= now)
    {
        return Err("The signed Release catalog has expired or has invalid freshness metadata.");
    }
    let channel_members = if channel.eq_ignore_ascii_case("all") {
        None
    } else {
        Some(
            document
                .get("channels")
                .and_then(|channels| channels.get(channel))
                .and_then(Value::as_array)
                .ok_or("The selected release channel isn't in the signed catalog.")?,
        )
    };
    let release = document
        .get("releases")
        .and_then(Value::as_array)
        .and_then(|releases| {
            releases
                .iter()
                .filter_map(|row| {
                    let id = row.get("id").and_then(Value::as_str)?;
                    let in_channel = channel_members
                        .is_none_or(|members| members.iter().any(|entry| entry.as_str() == Some(id)));
                    (parse_semver(id).is_some()
                        && version.is_none_or(|requested| requested == id)
                        && in_channel
                        && row.get("recalled_at").is_some_and(Value::is_null)
                        && row.get("published_at").and_then(Value::as_str).is_some())
                    .then_some((id, row))
                })
                .max_by(|(left, _), (right, _)| compare_semver(left, right))
        })
        .ok_or("No published, non-recalled release matched the signed channel and version.")?;
    let (id, release) = release;
    let manifest = release
        .get("manifest")
        .and_then(Value::as_str)
        .ok_or("Missing signed Release manifest.")?;
    let signature = release
        .get("signature")
        .and_then(Value::as_str)
        .ok_or("Missing Release manifest signature.")?;
    if !LifecycleHubState::verify_ed25519_b64(key, manifest.as_bytes(), signature) {
        return Err("The selected manifest doesn't match the trusted release key.");
    }
    let manifest: Value =
        serde_json::from_str(manifest).map_err(|_| "Invalid signed Release manifest.")?;
    if manifest.get("release_id").and_then(Value::as_str) != Some(id)
        || id.is_empty()
        || id.len() > 80
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    {
        return Err("The signed manifest doesn't identify the selected Release version.");
    }
    let source_commit = manifest
        .get("source_commit")
        .and_then(Value::as_str)
        .filter(|commit| {
            commit.len() == 40
                && commit
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                && commit.bytes().any(|b| b != b'0')
        })
        .ok_or("The signed Release doesn't identify the source checkout for its migrations.")?;
    let registry = match manifest
        .pointer("/distributions/oci/registry")
        .or_else(|| manifest.pointer("/distributions/oci/source_acr"))
    {
        Some(value) => value.as_str(),
        None => configured_registry,
    }
    .map(|url| url.strip_prefix("https://").unwrap_or(url))
    .filter(|host| {
        host.contains('.')
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
    })
    .ok_or("The signed Release doesn't specify a supported OCI registry.")?;
    let (_, mut images) = extract_manifest_images(&manifest);
    if images.is_empty() {
        if let Some(workloads) = manifest.get("workloads") {
            (_, images) = extract_manifest_images(&json!({"images": workloads}));
        }
    }
    let mut selected: BTreeMap<String, String> = ["console-v1", "operator-service", "core-control-plane"]
        .into_iter()
        .map(|component| {
            let digest = images
                .remove(component)
                .filter(|digest| is_valid_sha256_digest(digest))
                .ok_or("The signed manifest is missing an application image digest.")?;
            Ok((component.to_owned(), digest))
        })
        .collect::<Result<_, &'static str>>()?;
    for optional in ["pg-migrator", "lifecycle-agent"] {
        if let Some(digest) = images
            .remove(optional)
            .filter(|digest| is_valid_sha256_digest(digest))
        {
            selected.insert(String::from(optional), digest);
        }
    }
    // Only some installations have these, so they are not part of an update plan.
    for image in manifest.get("optional_images").and_then(Value::as_array).into_iter().flatten() {
        let text = |key: &str| image.get(key).and_then(Value::as_str);
        if let (Some("isolated-executor"), Some(digest)) =
            (text("component"), text("image_digest").filter(|digest| is_valid_sha256_digest(digest)))
        {
            selected.insert(String::from("isolated-executor"), digest.to_owned());
        }
    }
    Ok(InstallRelease {
        release_version: id.into(),
        registry: registry.into(),
        source_commit: source_commit.into(),
        images: selected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::base64::{engine::general_purpose::STANDARD, Engine as _};
    use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};

    #[test]
    fn an_unreachable_release_list_names_its_address() {
        assert!(unreachable_catalog("https://hub.example.com").contains("failed to connect to hub.example.com. Allow"));
    }

    #[test]
    fn only_a_status_may_join_the_address_of_the_list() {
        let key = "a".repeat(64);
        for good in ["UNREAD", "H1-0.7.5-2-N21.M11.%2B3-MX"] {
            assert!(is_status_query(&format!("installation={key}&status={good}")), "{good}");
        }
        for bad in ["", "UNREAD&x=1", "a b", "UNREAD#x"] {
            assert!(!is_status_query(&format!("installation={key}&status={bad}")), "{bad}");
        }
        assert!(!is_status_query("status=UNREAD"));
        assert!(!is_status_query("installation=abc&status=UNREAD"));
    }

    #[test]
    fn first_install_uses_only_the_pinned_current_channel_and_signed_images() -> Result<(), String>
    {
        let signer = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).map_err(|e| e.to_string())?;
        let key = STANDARD.encode(signer.public_key().as_ref());
        let at = "2026-12-20T01:00:00Z";
        let now = canonical_report_time(at).ok_or("invalid fixture time")?;
        let digest = format!("sha256:{}", "a".repeat(64));
        let mig_digest = format!("sha256:{}", "b".repeat(64));
        let entry = |id: &str, recalled: Option<&str>| {
            let manifest = json!({
                "release_id": id, "source_commit": "a".repeat(40),
                "images": [
                    {"component": "console-v1", "image_digest": digest},
                    {"component": "operator-service", "image_digest": digest},
                    {"component": "core-control-plane", "image_digest": digest},
                    {"component": "pg-migrator", "image_digest": mig_digest},
                    {"component": "lifecycle-agent", "image_digest": mig_digest},
                ],
                "optional_images": [
                    {"component": "isolated-executor", "image_digest": mig_digest},
                    {"component": "something-else", "image_digest": mig_digest},
                ],
            }).to_string();
            let signature = STANDARD.encode(signer.sign(manifest.as_bytes()).as_ref());
            json!({"id": id, "manifest": manifest, "signature": signature, "published_at": at, "recalled_at": recalled})
        };
        let document = json!({
            "schema_version": "fdai.release-catalog-export.v1", "expires_at": "2026-12-20T02:00:00Z",
            "channels": {"RELEASE": ["1.2.0", "1.10.0", "9.0.0"]},
            "releases": [entry("1.10.0", None), entry("1.2.0", None), entry("9.0.0", Some(at))],
        });
        let raw = document.to_string();
        let signature = STANDARD.encode(signer.sign(raw.as_bytes()).as_ref());
        let select = |body: &[u8], channel, version, timestamp| {
            verify_catalog_selection(
                &key,
                &signature,
                body,
                channel,
                version,
                timestamp,
                Some("release.example.invalid"),
            )
        };
        let selected = select(raw.as_bytes(), "RELEASE", None, now)?;
        assert_eq!(selected.release_version, "1.10.0");
        assert_eq!(&selected.images["console-v1"], &digest);
        assert_eq!(&selected.images["pg-migrator"], &mig_digest);
        assert_eq!(&selected.images["lifecycle-agent"], &mig_digest);
        assert_eq!(&selected.images["isolated-executor"], &mig_digest, "services are added from the same release");
        assert!(!selected.images.contains_key("something-else"));
        let selected_all = select(raw.as_bytes(), "all", None, now)?;
        assert_eq!(selected_all.release_version, "1.10.0");
        assert!(select(raw.as_bytes(), "RELEASE", Some("9.0.0"), now).is_err());
        assert!(select(raw.as_bytes(), "OTHER", None, now).is_err());
        assert!(select(raw.as_bytes(), "RELEASE", None, now + 3600).is_err());
        assert!(select(b"tampered", "RELEASE", None, now).is_err());
        assert!(verify_catalog_selection(
            &key,
            &signature,
            raw.as_bytes(),
            "RELEASE",
            None,
            now,
            None
        )
        .is_err());
        Ok(())
    }
}
