//! Lists Kubernetes objects inside the cluster and builds the snapshot that the observer delivers.
//!
//! Only object metadata is requested, so the API server never sends specs, environment values, or
//! status to the observer. A failed or partial list stops the snapshot, because Core reads a missing
//! object as an object that no longer exists.
#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::{
    sha256_hex, InventorySnapshotResource, InventorySnapshotSubmission, MAX_SNAPSHOT_RESOURCES,
};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::http_body_util::{BodyExt, Limited};
use fdai_http_runtime::hyper::{Request, StatusCode};
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::serde_json::{self, Value};
use fdai_http_runtime::ServiceHttpConnector;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

const LIST_PAGE_SIZE: usize = 200;
const MAX_LIST_PAGE_BYTES: usize = 16 * 1024 * 1024;
const LIST_TIMEOUT: Duration = Duration::from_secs(20);
const METADATA_ONLY: &str = "application/json;as=PartialObjectMetadataList;g=meta.k8s.io;v=v1";

/// One kind of object. The observer's Role allows reading each of them.
struct Listed {
    api_version: &'static str,
    plural: &'static str,
    kind: &'static str,
}

const fn listed(api_version: &'static str, plural: &'static str, kind: &'static str) -> Listed {
    Listed { api_version, plural, kind }
}

const NAMESPACED: [Listed; 17] = [
    listed("v1", "pods", "Pod"),
    listed("v1", "services", "Service"),
    listed("v1", "endpoints", "Endpoints"),
    listed("v1", "persistentvolumeclaims", "PersistentVolumeClaim"),
    listed("v1", "resourcequotas", "ResourceQuota"),
    listed("v1", "limitranges", "LimitRange"),
    listed("discovery.k8s.io/v1", "endpointslices", "EndpointSlice"),
    listed("batch/v1", "jobs", "Job"),
    listed("batch/v1", "cronjobs", "CronJob"),
    listed("apps/v1", "deployments", "Deployment"),
    listed("apps/v1", "replicasets", "ReplicaSet"),
    listed("apps/v1", "daemonsets", "DaemonSet"),
    listed("apps/v1", "statefulsets", "StatefulSet"),
    listed("autoscaling/v2", "horizontalpodautoscalers", "HorizontalPodAutoscaler"),
    listed("policy/v1", "poddisruptionbudgets", "PodDisruptionBudget"),
    listed("networking.k8s.io/v1", "ingresses", "Ingress"),
    listed("networking.k8s.io/v1", "networkpolicies", "NetworkPolicy"),
];

const CLUSTER_SCOPED: [Listed; 5] = [
    listed("v1", "namespaces", "Namespace"),
    listed("v1", "nodes", "Node"),
    listed("v1", "persistentvolumes", "PersistentVolume"),
    listed("networking.k8s.io/v1", "ingressclasses", "IngressClass"),
    listed("storage.k8s.io/v1", "storageclasses", "StorageClass"),
];

#[cfg(test)]
pub(crate) fn listed_kinds() -> impl Iterator<Item = &'static str> {
    NAMESPACED.iter().chain(&CLUSTER_SCOPED).map(|listed| listed.kind)
}

enum Token {
    /// The projected token of a Pod. Kubernetes replaces it, so it is read again for every request.
    File(PathBuf),
    Bearer(String),
}

/// The Kubernetes API of one cluster, for reads only.
pub struct ClusterApi {
    origin: String,
    token: Token,
    client: Client<ServiceHttpConnector, Body>,
}

/// The objects of one complete pass, and the cluster-wide kinds that the Role does not allow.
pub struct Collected {
    pub resources: Vec<InventorySnapshotResource>,
    pub not_permitted: Vec<&'static str>,
}

impl ClusterApi {
    /// Trusts only the cluster's own CA.
    pub fn new(host: &str, port: &str, ca_pem: &[u8], token_path: PathBuf) -> Result<Self, String> {
        let host = if host.contains(':') { format!("[{host}]") } else { String::from(host) };
        Self::at(format!("https://{host}:{port}"), ca_pem, Token::File(token_path))
    }

    /// The API from outside of the cluster, with the token of an Entra identity.
    pub(crate) fn from_outside(origin: String, ca_pem: &[u8], token: String) -> Result<Self, String> {
        Self::at(origin, ca_pem, Token::Bearer(token))
    }

    fn at(origin: String, ca_pem: &[u8], token: Token) -> Result<Self, String> {
        let client = fdai_http_runtime::build_private_https_client(Some(ca_pem), false).map_err(|e| format!("cluster CA: {e}"))?;
        Ok(Self { origin, token, client })
    }

    /// Lists every kind in the allowed namespaces, or in the whole cluster when `namespaces` is `None`.
    pub async fn collect(&self, namespaces: Option<&[String]>) -> Result<Collected, String> {
        let mut found = Collected { resources: Vec::new(), not_permitted: Vec::new() };
        for kind in &NAMESPACED {
            match namespaces {
                None => {
                    if !self.list(kind, None, &mut found.resources).await? {
                        return Err(format!("the cluster does not allow listing {}", kind.plural));
                    }
                }
                Some(names) => {
                    for name in names {
                        if !self.list(kind, Some(name), &mut found.resources).await? {
                            return Err(format!("namespace {name} does not allow listing {}", kind.plural));
                        }
                    }
                }
            }
        }
        for kind in &CLUSTER_SCOPED {
            if !self.list(kind, None, &mut found.resources).await? {
                found.not_permitted.push(kind.plural);
            }
        }
        found.resources.sort_by(|a, b| a.resource_uid.cmp(&b.resource_uid));
        Ok(found)
    }

    /// Adds every object of one kind. Returns `false` when the Role does not allow the list.
    async fn list(
        &self,
        kind: &Listed,
        namespace: Option<&str>,
        into: &mut Vec<InventorySnapshotResource>,
    ) -> Result<bool, String> {
        let mut resume: Option<String> = None;
        let mut seen: BTreeSet<String> = BTreeSet::new();
        loop {
            let path = list_path(kind, namespace, resume.as_deref());
            let (status, body) = self.get(&path, METADATA_ONLY, LIST_TIMEOUT).await?;
            match status {
                StatusCode::OK => {}
                StatusCode::FORBIDDEN => return Ok(false),
                // An API that this cluster version does not serve has no objects.
                StatusCode::NOT_FOUND => return Ok(true),
                other => return Err(format!("listing {} failed (HTTP {other})", kind.plural)),
            }
            let (page, next) = parse_page(kind, &body)?;
            into.extend(page.into_iter().filter(|item| seen.insert(item.resource_uid.clone())));
            if into.len() > MAX_SNAPSHOT_RESOURCES {
                return Err(format!("the cluster has more than {MAX_SNAPSHOT_RESOURCES} objects"));
            }
            match next {
                Some(token) => resume = Some(token),
                None => return Ok(true),
            }
        }
    }

    pub(crate) async fn get(&self, path: &str, accept: &str, limit: Duration) -> Result<(StatusCode, Vec<u8>), String> {
        let token = match &self.token {
            Token::Bearer(token) => token.clone(),
            Token::File(path) => tokio::fs::read_to_string(path)
                .await
                .map_err(|e| format!("cannot read the cluster token: {e}"))?,
        };
        let request = Request::builder()
            .uri(format!("{}{path}", self.origin))
            .header("accept", accept)
            .header("authorization", format!("Bearer {}", token.trim()))
            .body(Body::empty())
            .map_err(|_| String::from("cannot build the Kubernetes request"))?;
        tokio::time::timeout(limit, async {
            let response = self
                .client
                .request(request)
                .await
                .map_err(|e| format!("the Kubernetes API is not reachable: {e}"))?;
            let status = response.status();
            let body = Limited::new(response.into_body(), MAX_LIST_PAGE_BYTES)
                .collect()
                .await
                .map_err(|e| format!("reading the Kubernetes answer failed: {e}"))?;
            Ok((status, body.to_bytes().to_vec()))
        })
        .await
        .map_err(|_| String::from("the Kubernetes API did not answer in time"))?
    }
}

fn list_path(kind: &Listed, namespace: Option<&str>, resume: Option<&str>) -> String {
    let root = if kind.api_version.contains('/') { "/apis" } else { "/api" };
    let scope = namespace.map_or_else(String::new, |name| format!("/namespaces/{name}"));
    let resume = resume.map_or_else(String::new, |token| format!("&continue={token}"));
    format!("{root}/{}{scope}/{}?limit={LIST_PAGE_SIZE}{resume}", kind.api_version, kind.plural)
}

fn parse_page(
    kind: &Listed,
    body: &[u8],
) -> Result<(Vec<InventorySnapshotResource>, Option<String>), String> {
    let unreadable = || format!("the list of {} is not readable", kind.plural);
    let page: Value = serde_json::from_slice(body).map_err(|_| unreadable())?;
    let text = |item: &Value, field: &str| {
        item["metadata"][field].as_str().map(String::from).unwrap_or_default()
    };
    // Kubernetes writes an empty list in this format as null.
    let items = match page.get("items") {
        Some(Value::Null) => &[][..],
        Some(Value::Array(items)) => items,
        _ => return Err(unreadable()),
    };
    let mut resources = Vec::with_capacity(items.len());
    for item in items {
        let resource = InventorySnapshotResource {
            resource_uid: text(item, "uid"),
            api_version: String::from(kind.api_version),
            kind: String::from(kind.kind),
            namespace: text(item, "namespace"),
            name: text(item, "name"),
            resource_version: text(item, "resourceVersion"),
        };
        resource.validate().map_err(|e| format!("{} in the list of {}", e, kind.plural))?;
        resources.push(resource);
    }
    let next = page["metadata"]["continue"].as_str().filter(|token| !token.is_empty());
    if next.is_some_and(|token| {
        !token.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'='))
    }) {
        return Err(unreadable());
    }
    Ok((resources, next.map(String::from)))
}

/// The snapshot of one pass. Its generation is the time of the pass, so it keeps growing after a
/// restart without the observer having to store anything.
pub fn build_submission(
    cluster_ref: &str,
    resources: Vec<InventorySnapshotResource>,
    observed_at_epoch_s: i64,
) -> Result<InventorySnapshotSubmission, String> {
    let encoded = serde_json::to_vec(&resources).map_err(|e| format!("encoding failed: {e}"))?;
    Ok(InventorySnapshotSubmission {
        cluster_ref: String::from(cluster_ref),
        generation_sequence: u64::try_from(observed_at_epoch_s)
            .map_err(|_| String::from("the clock is before 1970"))?,
        observed_at_epoch_s,
        producer_revision: format!("fdai-aks-observer/{}", env!("CARGO_PKG_VERSION")),
        content_digest: sha256_hex(&encoded),
        resources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::aks_outbound_connector::{
        CLUSTER_SCOPED_INVENTORY_RESOURCES, NAMESPACED_INVENTORY_RESOURCES,
    };

    /// A kind that the Role does not allow would stop every snapshot.
    #[test]
    fn the_observer_lists_exactly_the_kinds_that_its_role_allows() {
        let allowed = |groups: &[(&str, &[&str])]| -> BTreeSet<String> {
            groups
                .iter()
                .flat_map(|(group, names)| names.iter().map(move |name| format!("{group}/{name}")))
                .collect()
        };
        let read = |kinds: &[Listed]| -> BTreeSet<String> {
            kinds
                .iter()
                .map(|kind| {
                    let group = kind.api_version.split_once('/').map_or("", |(group, _)| group);
                    format!("{group}/{}", kind.plural)
                })
                .collect()
        };
        assert_eq!(read(&NAMESPACED), allowed(&NAMESPACED_INVENTORY_RESOURCES));
        assert_eq!(read(&CLUSTER_SCOPED), allowed(&CLUSTER_SCOPED_INVENTORY_RESOURCES));
    }

    #[test]
    fn a_page_keeps_only_the_identity_of_each_object() -> Result<(), String> {
        let body = br#"{"kind":"PartialObjectMetadataList","metadata":{"continue":"abc-_="},
            "items":[{"metadata":{"uid":"u1","name":"web","namespace":"shop","resourceVersion":"7",
            "annotations":{"note":"private text"}}}]}"#;
        let (items, next) = parse_page(&NAMESPACED[0], body)?;
        assert_eq!(next.as_deref(), Some("abc-_="));
        assert_eq!(
            list_path(&NAMESPACED[9], Some("shop"), next.as_deref()),
            "/apis/apps/v1/namespaces/shop/deployments?limit=200&continue=abc-_="
        );
        let sent = serde_json::to_string(&build_submission("aks-1", items, 1_000)?)
            .map_err(|e| e.to_string())?;
        assert!(sent.contains("\"kind\":\"Pod\"") && sent.contains("\"generation_sequence\":1000"));
        assert!(!sent.contains("private text"));

        let empty = br#"{"kind":"PartialObjectMetadataList","metadata":{"resourceVersion":"9"},"items":null}"#;
        assert_eq!(parse_page(&NAMESPACED[0], empty)?.0.len(), 0);

        for broken in [&b"{}"[..], b"no", br#"{"items":[{"metadata":{"name":"no-uid"}}]}"#,
            br#"{"items":[],"metadata":{"continue":"a&b"}}"#]
        {
            assert!(parse_page(&NAMESPACED[0], broken).is_err());
        }
        Ok(())
    }
}
