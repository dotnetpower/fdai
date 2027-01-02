// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Passes on the image signatures of published releases. A network can allow this Hub and still block the
//! registry that the signatures come from. The computer that asks checks each signature itself.

use crate::hub_routes::json_resp;
use crate::hub_state::{PersistedReleaseHubData, ReleaseHubState};
use fdai_http_runtime::axum::extract::{Path, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::axum::routing::get;
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::image_signature::{relay_signatures, RELAY_PATH};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Semaphore};

const KEEP: Duration = Duration::from_secs(3600);
const MAX_KEPT: usize = 256;
const MAX_READS: usize = 8;

struct Relay {
    hub: Arc<ReleaseHubState>,
    kept: Mutex<HashMap<String, (Instant, Value)>>,
    reads: Semaphore,
}

/// The registry of an image that a published release names. Nothing else is read for a caller.
fn registry_of(data: &PersistedReleaseHubData, repository: &str, digest: &str) -> Option<String> {
    let published = data.releases.values().filter(|r| r.published_at.is_some() && r.recalled_at.is_none());
    published.filter(|release| release.manifest.contains(digest)).find_map(|release| {
        let manifest: Value = serde_json::from_str(&release.manifest).ok()?;
        let mut listed = ["images", "optional_images"].into_iter().filter_map(|key| manifest.get(key)?.as_array()).flatten();
        let named = listed.any(|image| {
            image.get("repository").and_then(Value::as_str) == Some(repository)
                && image.get("image_digest").and_then(Value::as_str) == Some(digest)
        });
        let registry = manifest.pointer("/distributions/oci/registry").and_then(Value::as_str)?;
        named.then(|| registry.to_owned())
    })
}

async fn read(State(relay): State<Arc<Relay>>, Path((repository, digest)): Path<(String, String)>) -> Response {
    let answer = |status: StatusCode, body: &Value| json_resp(status, body, &[], false);
    let registry = relay.hub.data.read().ok().and_then(|data| registry_of(&data, &repository, &digest));
    let Some(registry) = registry else {
        return answer(StatusCode::NOT_FOUND, &json!({"error": "No published release has this image."}));
    };
    let key = format!("{repository}@{digest}");
    if let Some((_, body)) = relay.kept.lock().await.get(&key).filter(|(since, _)| since.elapsed() < KEEP) {
        return answer(StatusCode::OK, body);
    }
    let Ok(_turn) = relay.reads.try_acquire() else {
        return answer(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "Too many signature reads. Try again."}));
    };
    match relay_signatures(&registry, &repository, &digest).await {
        Ok(body) => {
            let mut kept = relay.kept.lock().await;
            if kept.len() >= MAX_KEPT {
                kept.clear();
            }
            kept.insert(key, (Instant::now(), body.clone()));
            answer(StatusCode::OK, &body)
        }
        Err(_) => answer(StatusCode::BAD_GATEWAY, &json!({"error": "The registry of this image did not answer."})),
    }
}

pub(crate) fn routes(hub: Arc<ReleaseHubState>) -> Router<Arc<ReleaseHubState>> {
    let relay = Arc::new(Relay { hub, kept: Mutex::new(HashMap::new()), reads: Semaphore::new(MAX_READS) });
    Router::new().route(&format!("{RELAY_PATH}{{repository}}/{{digest}}"), get(read)).with_state(relay)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_images_of_published_releases_are_read() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let mut data = PersistedReleaseHubData::fresh();
        data.releases.clear();
        let release = |published: bool, recalled: bool| {
            let manifest = json!({
                "distributions": {"oci": {"registry": "registry.example.com"}},
                "images": [{"component": "console-v1", "repository": "fdai-console-v1", "image_digest": digest}],
                "optional_images": [{"component": "isolated-executor", "repository": "fdai-isolated-executor", "image_digest": digest}],
            });
            crate::hub_state::StoredRelease {
                id: String::from("1.0.0"),
                label: String::from("v1.0.0"),
                manifest: manifest.to_string(),
                digest: String::new(),
                signature: None,
                published_at: published.then(|| String::from("2026-12-28T00:00:00Z")),
                recalled_at: recalled.then(|| String::from("2026-12-28T00:00:00Z")),
                capability_ids: Vec::new(),
                stencil_id: None,
            }
        };
        for (published, recalled, expected) in [(true, false, Some("registry.example.com")), (false, false, None), (true, true, None)] {
            data.releases.insert(String::from("1.0.0"), release(published, recalled));
            assert_eq!(registry_of(&data, "fdai-console-v1", &digest).as_deref(), expected);
        }
        data.releases.insert(String::from("1.0.0"), release(true, false));
        assert_eq!(registry_of(&data, "fdai-isolated-executor", &digest).as_deref(), Some("registry.example.com"));
        assert_eq!(registry_of(&data, "other", &digest), None);
        assert_eq!(registry_of(&data, "fdai-console-v1", &digest.replace('a', "b")), None);
    }
}
