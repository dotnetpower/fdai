// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Lists Kubernetes objects inside the cluster and builds the snapshot that the observer delivers.
//!
//! For most kinds only the metadata is requested, so the API server never sends their content. The image
//! names of workloads and Pods exist only in their full description. That answer is read with types that
//! know the metadata and the image names alone, so environment values and the rest are skipped while reading
//! and never stored or sent. A failed or partial list stops the snapshot, because Core reads a missing
//! object as an object that no longer exists.
#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::{
    is_image_name, sha256_hex, InventorySnapshotResource, InventorySnapshotSubmission,
    MAX_SNAPSHOT_RESOURCES, MAX_WORKLOAD_IMAGES,
};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::http_body_util::{BodyExt, LengthLimitError, Limited};
use fdai_http_runtime::hyper::{Request, StatusCode};
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::serde_json;
use fdai_http_runtime::ServiceHttpConnector;
use serde::{Deserialize, Deserializer};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::Duration;

const LIST_PAGE_SIZE: usize = 200;
/// A full description can have hundreds of kilobytes. When a page is still too large, it is asked again smaller.
const FULL_PAGE_SIZE: usize = 50;
const PAGE_TOO_LARGE: &str = "the Kubernetes answer is too large";
const MAX_LIST_PAGE_BYTES: usize = 16 * 1024 * 1024;
const LIST_TIMEOUT: Duration = Duration::from_secs(20);
const METADATA_ONLY: &str = "application/json;as=PartialObjectMetadataList;g=meta.k8s.io;v=v1";
const FULL: &str = "application/json";
/// The kinds that say which images they start. A Pod adds what it really runs to the workload it belongs to.
const WORKLOADS: [&str; 5] = ["Deployment", "DaemonSet", "StatefulSet", "CronJob", "Job"];
/// Pod, ReplicaSet, Deployment is the longest known way. The limit only stops a circle.
const MAX_OWNERS: usize = 5;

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
        let mut found: Vec<Object> = Vec::new();
        let mut not_permitted = Vec::new();
        for kind in &NAMESPACED {
            match namespaces {
                None => {
                    if !self.list(kind, None, &mut found).await? {
                        return Err(format!("the cluster does not allow listing {}", kind.plural));
                    }
                }
                Some(names) => {
                    for name in names {
                        if !self.list(kind, Some(name), &mut found).await? {
                            return Err(format!("namespace {name} does not allow listing {}", kind.plural));
                        }
                    }
                }
            }
        }
        for kind in &CLUSTER_SCOPED {
            if !self.list(kind, None, &mut found).await? {
                not_permitted.push(kind.plural);
            }
        }
        let mut resources = give_images_to_workloads(found);
        resources.sort_by(|a, b| a.resource_uid.cmp(&b.resource_uid));
        Ok(Collected { resources, not_permitted })
    }

    /// Adds every object of one kind. Returns `false` when the Role does not allow the list.
    async fn list(
        &self,
        kind: &Listed,
        namespace: Option<&str>,
        into: &mut Vec<Object>,
    ) -> Result<bool, String> {
        let mut resume: Option<String> = None;
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let full = kind.kind == "Pod" || WORKLOADS.contains(&kind.kind);
        let (accept, mut size) = if full { (FULL, FULL_PAGE_SIZE) } else { (METADATA_ONLY, LIST_PAGE_SIZE) };
        loop {
            let path = list_path(kind, namespace, size, resume.as_deref());
            let (status, body) = match self.get(&path, accept, LIST_TIMEOUT).await {
                Err(reason) if reason == PAGE_TOO_LARGE && size > 1 => {
                    size = (size / 5).max(1);
                    continue;
                }
                answer => answer?,
            };
            match status {
                StatusCode::OK => {}
                StatusCode::FORBIDDEN => return Ok(false),
                // An API that this cluster version does not serve has no objects.
                StatusCode::NOT_FOUND => return Ok(true),
                other => return Err(format!("listing {} failed (HTTP {other})", kind.plural)),
            }
            let (page, next) = parse_page(kind, &body)?;
            into.extend(page.into_iter().filter(|item| seen.insert(item.resource.resource_uid.clone())));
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
                .map_err(|e| {
                    if e.is::<LengthLimitError>() {
                        String::from(PAGE_TOO_LARGE)
                    } else {
                        format!("reading the Kubernetes answer failed: {e}")
                    }
                })?;
            Ok((status, body.to_bytes().to_vec()))
        })
        .await
        .map_err(|_| String::from("the Kubernetes API did not answer in time"))?
    }
}

fn list_path(kind: &Listed, namespace: Option<&str>, size: usize, resume: Option<&str>) -> String {
    let root = if kind.api_version.contains('/') { "/apis" } else { "/api" };
    let scope = namespace.map_or_else(String::new, |name| format!("/namespaces/{name}"));
    let resume = resume.map_or_else(String::new, |token| format!("&continue={token}"));
    format!("{root}/{}{scope}/{}?limit={size}{resume}", kind.api_version, kind.plural)
}

/// One listed object, and the object that controls it.
struct Object {
    resource: InventorySnapshotResource,
    owner: Option<String>,
}

// Only these fields leave the answer. Everything else in it is skipped.

/// Kubernetes writes an empty list as null in some answers.
fn or_empty<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Vec<T>, D::Error> {
    Option::<Vec<T>>::deserialize(from).map(Option::unwrap_or_default)
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    metadata: PageMetadata,
    #[serde(deserialize_with = "or_empty")]
    items: Vec<Item>,
}

#[derive(Default, Deserialize)]
struct PageMetadata {
    #[serde(rename = "continue")]
    next: Option<String>,
}

#[derive(Deserialize)]
struct Item {
    metadata: Metadata,
    spec: Option<Spec>,
    status: Option<Status>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    #[serde(default)]
    uid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    namespace: String,
    #[serde(default)]
    resource_version: String,
    #[serde(default, deserialize_with = "or_empty")]
    owner_references: Vec<Owner>,
}

#[derive(Deserialize)]
struct Owner {
    uid: String,
    #[serde(default)]
    controller: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    phase: Option<String>,
    /// Of a DaemonSet: how many nodes it fits.
    desired_number_scheduled: Option<u64>,
    #[serde(default, deserialize_with = "or_empty")]
    container_statuses: Vec<Started>,
    #[serde(default, deserialize_with = "or_empty")]
    init_container_statuses: Vec<Started>,
    #[serde(default, deserialize_with = "or_empty")]
    ephemeral_container_statuses: Vec<Started>,
}

/// Which image a container really got. A tag can point to another image by now.
#[derive(Deserialize)]
struct Started {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "imageID")]
    image_id: String,
}

impl Status {
    /// Container name and digest. An ID without a repository is the digest of another document.
    fn digests(&self) -> HashMap<&str, &str> {
        let all = self.container_statuses.iter().chain(&self.init_container_statuses).chain(&self.ephemeral_container_statuses);
        all.filter_map(|c| Some((c.name.as_str(), c.image_id.split_once('@')?.1)))
            .filter(|(_, digest)| digest.strip_prefix("sha256:").is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())))
            .collect()
    }
}

/// The containers of a Pod, directly or below the template of a workload.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    #[serde(default, deserialize_with = "or_empty")]
    containers: Vec<Container>,
    #[serde(default, deserialize_with = "or_empty")]
    init_containers: Vec<Container>,
    #[serde(default, deserialize_with = "or_empty")]
    ephemeral_containers: Vec<Container>,
    #[serde(alias = "jobTemplate")]
    template: Option<Template>,
}

#[derive(Deserialize)]
struct Template {
    spec: Option<Box<Spec>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Container {
    #[serde(default)]
    name: String,
    #[serde(default)]
    image: String,
    restart_policy: Option<String>,
}

impl Spec {
    /// Adds the digest of what runs to the name that somebody wrote.
    fn add_digests(&mut self, digests: &HashMap<&str, &str>) {
        for container in self.containers.iter_mut().chain(&mut self.init_containers).chain(&mut self.ephemeral_containers) {
            if let Some(digest) = digests.get(container.name.as_str()).filter(|_| !container.image.is_empty() && !container.image.contains('@')) {
                container.image = format!("{}@{digest}", container.image);
            }
        }
    }

    /// The images that run, and those that run only at the start.
    fn images(&self) -> (Vec<String>, Vec<String>) {
        if let Some(inner) = self.template.as_ref().and_then(|template| template.spec.as_ref()) {
            return inner.images();
        }
        // An init container that always restarts is a sidecar and runs as long as the Pod.
        let (sidecars, starters): (Vec<&Container>, Vec<&Container>) =
            self.init_containers.iter().partition(|c| c.restart_policy.as_deref() == Some("Always"));
        let running = self.containers.iter().chain(&self.ephemeral_containers).chain(sidecars);
        images_of(running.map(|c| c.image.as_str()), starters.iter().map(|c| c.image.as_str()))
    }
}

/// Sorted names, each once. A name that is none is left out: one unusual workload must not stop the
/// whole snapshot. A name without its digest adds nothing where the same name has one.
fn images_of<'a>(
    running: impl Iterator<Item = &'a str>,
    at_start: impl Iterator<Item = &'a str>,
) -> (Vec<String>, Vec<String>) {
    let running: BTreeSet<&str> = running.map(str::trim).filter(|image| is_image_name(image)).collect();
    let at_start: BTreeSet<&str> =
        at_start.map(str::trim).filter(|image| is_image_name(image) && !running.contains(image)).collect();
    let exact: BTreeSet<&str> = running.iter().chain(&at_start).filter_map(|image| image.split_once('@')).map(|(name, _)| name).collect();
    let keep = |images: BTreeSet<&str>| images.into_iter().filter(|image| !exact.contains(image)).take(MAX_WORKLOAD_IMAGES).map(String::from).collect();
    (keep(running), keep(at_start))
}

fn parse_page(kind: &Listed, body: &[u8]) -> Result<(Vec<Object>, Option<String>), String> {
    let unreadable = || format!("the list of {} is not readable", kind.plural);
    let page: Page = serde_json::from_slice(body).map_err(|_| unreadable())?;
    let mut objects = Vec::with_capacity(page.items.len());
    for Item { metadata, spec, status } in page.items {
        // A finished Pod runs nothing any more, and a DaemonSet that fits no node runs nothing at all.
        let ended = status.as_ref().is_some_and(|status| {
            matches!(status.phase.as_deref(), Some("Succeeded" | "Failed")) || status.desired_number_scheduled == Some(0)
        });
        let images_of_spec = |mut spec: Spec| {
            spec.add_digests(&status.as_ref().map(Status::digests).unwrap_or_default());
            spec.images()
        };
        let (images, init_images) = spec.filter(|_| !ended).map(images_of_spec).unwrap_or_default();
        let resource = InventorySnapshotResource {
            resource_uid: metadata.uid,
            api_version: String::from(kind.api_version),
            kind: String::from(kind.kind),
            namespace: metadata.namespace,
            name: metadata.name,
            resource_version: metadata.resource_version,
            images,
            init_images,
        };
        resource.validate().map_err(|e| format!("{} in the list of {}", e, kind.plural))?;
        let owner = metadata.owner_references.into_iter().find(|owner| owner.controller).map(|owner| owner.uid);
        objects.push(Object { resource, owner });
    }
    let next = page.metadata.next.filter(|token| !token.is_empty());
    if next.as_deref().is_some_and(|token| {
        !token.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'='))
    }) {
        return Err(unreadable());
    }
    Ok((objects, next))
}

/// Moves the images of every Pod to the workload it belongs to, so that hundreds of equal Pods count once.
/// The workload then also names what only its Pods have: a container that the cluster adds, or the version
/// before an unfinished update. A Pod without a known workload keeps its own images.
fn give_images_to_workloads(mut objects: Vec<Object>) -> Vec<InventorySnapshotResource> {
    let at: HashMap<String, usize> =
        objects.iter().enumerate().map(|(at, object)| (object.resource.resource_uid.clone(), at)).collect();
    let workload_of = |objects: &[Object], pod: usize| {
        let mut current = pod;
        for _ in 0..MAX_OWNERS {
            current = *at.get(objects[current].owner.as_ref()?)?;
            if WORKLOADS.contains(&objects[current].resource.kind.as_str()) {
                return Some(current);
            }
        }
        None
    };
    for pod in 0..objects.len() {
        if objects[pod].resource.kind != "Pod" {
            continue;
        }
        let Some(workload) = workload_of(&objects, pod) else { continue };
        let running = std::mem::take(&mut objects[pod].resource.images);
        let at_start = std::mem::take(&mut objects[pod].resource.init_images);
        let into = &mut objects[workload].resource;
        let merged = images_of(
            into.images.iter().chain(&running).map(String::as_str),
            into.init_images.iter().chain(&at_start).map(String::as_str),
        );
        (into.images, into.init_images) = merged;
    }
    objects.into_iter().map(|object| object.resource).collect()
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
            list_path(&NAMESPACED[9], Some("shop"), 200, next.as_deref()),
            "/apis/apps/v1/namespaces/shop/deployments?limit=200&continue=abc-_="
        );
        let sent = serde_json::to_string(&build_submission("aks-1", give_images_to_workloads(items), 1_000)?)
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

    /// Reads the objects of one kind as the API server sends them, with a value that must not get out.
    fn read(plural: &str, items: serde_json::Value) -> Vec<Object> {
        let kind = NAMESPACED.iter().find(|kind| kind.plural == plural).unwrap();
        let body = serde_json::json!({ "kind": "List", "metadata": { "resourceVersion": "1" }, "items": items });
        parse_page(kind, body.to_string().as_bytes()).unwrap().0
    }

    #[test]
    fn a_pod_names_the_image_that_it_really_runs() {
        use serde_json::json;
        let digest = |n: u8| format!("sha256:{}", n.to_string().repeat(64));
        let meta = |uid: &str, owner: Option<&str>| json!({ "uid": uid, "name": uid, "namespace": "shop", "resourceVersion": "1",
            "ownerReferences": owner.map(|uid| json!([{ "uid": uid, "controller": true }])) });
        let mut objects = read("pods", json!([{ "metadata": meta("web-1", Some("web")),
            "status": { "phase": "Running",
                "containerStatuses": [{ "name": "a", "imageID": format!("docker-pullable://reg/web@{}", digest(1)) },
                    { "name": "b", "imageID": digest(2) }, { "name": "c", "imageID": "reg/x@sha256:short" }],
                "initContainerStatuses": [{ "name": "i", "imageID": format!("reg/setup@{}", digest(3)) }] },
            "spec": { "containers": [{ "name": "a", "image": "reg/web:2" }, { "name": "b", "image": "reg/b:1" }, { "name": "c", "image": "reg/c:1" }],
                "initContainers": [{ "name": "i", "image": "reg/setup:1" }] } }]));
        objects.extend(read("daemonsets", json!([{ "metadata": meta("web", None),
            "spec": { "template": { "spec": { "containers": [{ "name": "a", "image": "reg/web:2" }] } } } },
            { "metadata": meta("windows", None), "status": { "desiredNumberScheduled": 0 },
            "spec": { "template": { "spec": { "containers": [{ "name": "a", "image": "reg/windows:1" }] } } } }])));
        let resources = give_images_to_workloads(objects);
        let web = resources.iter().find(|r| r.name == "web").unwrap();
        assert_eq!(web.images, [String::from("reg/b:1"), String::from("reg/c:1"), format!("reg/web:2@{}", digest(1))]);
        assert_eq!(web.init_images, [format!("reg/setup:1@{}", digest(3))]);
        assert!(resources.iter().find(|r| r.name == "windows").unwrap().images.is_empty(), "no node runs it");
    }

    #[test]
    fn every_image_that_runs_is_named_once_where_it_belongs() {
        use serde_json::json;
        let of = |uid: &str, owner: &str| {
            let owners = json!([{ "uid": "someone", "controller": false }, { "uid": owner, "controller": true }]);
            json!({ "uid": uid, "name": uid, "namespace": "shop", "resourceVersion": "1",
                "ownerReferences": if owner.is_empty() { json!(null) } else { owners } })
        };
        let env = json!([{ "name": "PASSWORD", "value": "private text" }]);
        let web = json!({
            "containers": [{ "name": "a", "image": "reg/web:2", "env": env }, { "name": "b", "image": "<none>" }],
            "initContainers": [{ "image": "reg/setup:1", "env": env }, { "image": "reg/web:2" },
                { "image": "reg/sidecar:1", "restartPolicy": "Always" }],
        });
        let pod = |uid: &str, owner: &str, image: &str, phase: &str| {
            json!({ "metadata": of(uid, owner), "status": { "phase": phase },
                "spec": { "containers": [{ "image": image }], "initContainers": null,
                    "ephemeralContainers": [{ "image": "reg/debug:1" }] } })
        };
        let mut objects = read("pods", json!([
            pod("web-old", "web-rs", "reg/web:1", "Running"),
            pod("static", "node-1", "reg/proxy:1", "Running"),
            pod("alone", "", "reg/alone:1", "Pending"),
            pod("done", "", "reg/done:1", "Succeeded"),
        ]));
        objects.extend(read("replicasets", json!([{ "metadata": of("web-rs", "web") }])));
        objects.extend(read("deployments", json!([{ "metadata": of("web", ""), "spec": { "replicas": 1, "template": { "spec": web } } }])));
        objects.extend(read("cronjobs", json!([{ "metadata": of("night", ""),
            "spec": { "jobTemplate": { "spec": { "template": { "spec": { "containers": [{ "image": "reg/night:1" }] } } } } } }])));
        let resources = give_images_to_workloads(objects);
        let named: Vec<(&str, String, String)> = resources
            .iter()
            .filter(|r| !r.images.is_empty())
            .map(|r| (r.name.as_str(), r.images.join(" "), r.init_images.join(" ")))
            .collect();
        let row = |name, running: &str, start: &str| (name, String::from(running), String::from(start));
        assert_eq!(named, [
            row("static", "reg/debug:1 reg/proxy:1", ""),
            row("alone", "reg/alone:1 reg/debug:1", ""),
            row("web", "reg/debug:1 reg/sidecar:1 reg/web:1 reg/web:2", "reg/setup:1"),
            row("night", "reg/night:1", ""),
        ]);
        assert!(!serde_json::to_string(&resources).unwrap().contains("private text"));
    }
}
