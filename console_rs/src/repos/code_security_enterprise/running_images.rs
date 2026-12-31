// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which Azure and Kubernetes resources run a container image that was checked.
//!
//! An image and a resource belong together only when both name the same repository and the same digest or
//! tag. A similar name proves nothing, so it is never used here.

#[allow(unused_imports)]
use super::*;
use std::collections::HashSet;

/// Every container of a Container App, a job, a container group, an App Service, a Kubernetes workload and a
/// Pod without one. The last column holds the images that run only until the others start.
const IMAGES_SQL: &str = "SELECT id, COALESCE(NULLIF(properties->>'name', ''), id), COALESCE(properties->>'type', ''), \
        images::text, COALESCE(properties #>> '{properties,namespace}', ''), starters::text \
     FROM (SELECT id, properties, \
             jsonb_path_query_array(properties, '$.properties.properties.template.containers[*].image') \
             || jsonb_path_query_array(properties, '$.properties.properties.containers[*].properties.image') \
             || jsonb_path_query_array(properties, '$.properties.properties.siteConfig.linuxFxVersion') \
             || jsonb_path_query_array(properties, '$.properties.images[*]') AS images, \
             jsonb_path_query_array(properties, '$.properties.properties.template.initContainers[*].image') \
             || jsonb_path_query_array(properties, '$.properties.initImages[*]') AS starters \
           FROM ontology_resource WHERE object_type = 'Resource') r \
     WHERE jsonb_array_length(images || starters) > 0 ORDER BY id LIMIT 5000";
/// Clusters of which no workload with an image is stored: nobody can say what they run.
const UNREAD_CLUSTERS_SQL: &str = "SELECT COALESCE(NULLIF(c.properties->>'name', ''), c.id) FROM ontology_resource c \
     WHERE c.object_type = 'Resource' AND c.properties->>'type' = 'kubernetes-cluster' \
       AND NOT EXISTS (SELECT 1 FROM ontology_resource k WHERE k.object_type = 'Resource' \
         AND starts_with(k.id, c.id || '/kubernetes/') AND k.properties #> '{properties,images}' IS NOT NULL) \
     ORDER BY 1 LIMIT 100";

pub(super) struct Runner {
    pub id: String,
    pub name: String,
    pub resource_type: String,
    pub namespace: String,
    pub images: Vec<ImageRef>,
    /// Run only when the resource starts.
    pub starters: Vec<ImageRef>,
}

/// What the inventory knows about running images.
#[derive(Default)]
pub(super) struct RunningImages {
    pub runners: Vec<Runner>,
    /// Whether the inventory was read at all.
    pub read: bool,
    pub unread_clusters: Vec<String>,
}

/// An image reference without the parts that only say how it is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ImageRef {
    repository: String,
    tag: String,
    digest: String,
}

impl ImageRef {
    pub(super) fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let raw = ["registry://", "docker://", "DOCKER|"].iter().find_map(|start| raw.strip_prefix(start)).unwrap_or(raw);
        let (name, digest) = raw.split_once('@').unwrap_or((raw, ""));
        // A colon before the last slash is the port of the registry.
        let after_slash = name.rfind('/').map_or(0, |at| at + 1);
        let (repository, tag) = match name[after_slash..].rfind(':') {
            Some(at) => (&name[..after_slash + at], &name[after_slash + at + 1..]),
            None => (name, ""),
        };
        let host = repository.split('/').next().unwrap_or("");
        let has_host = repository.contains('/') && (host.contains(['.', ':']) || host == "localhost");
        let repository = match (has_host, repository.contains('/')) {
            (true, _) => repository.to_string(),
            (false, true) => format!("docker.io/{repository}"),
            (false, false) => format!("docker.io/library/{repository}"),
        };
        let known = !name.is_empty() && !raw.contains([' ', '|', '\\']);
        known.then(|| Self {
            repository: repository.to_ascii_lowercase(),
            tag: if tag.is_empty() && digest.is_empty() { String::from("latest") } else { tag.to_string() },
            digest: digest.to_ascii_lowercase(),
        })
    }

    /// `registry://host/repository:tag@digest`. A digest alone is enough, and the tag stays for the reader.
    pub(super) fn target(&self) -> String {
        let tag = if self.tag.is_empty() { String::new() } else { format!(":{}", self.tag) };
        let digest = if self.digest.is_empty() { String::new() } else { format!("@{}", self.digest) };
        format!("registry://{}{tag}{digest}", self.repository)
    }

    pub(super) fn is_same(&self, other: &Self) -> bool {
        self.repository == other.repository
            && if self.digest.is_empty() || other.digest.is_empty() {
                !self.tag.is_empty() && self.tag == other.tag
            } else {
                self.digest == other.digest
            }
    }
}

fn refs(images: &str) -> Vec<ImageRef> {
    let images = serde_json::from_str::<Vec<String>>(images).unwrap_or_default();
    images.iter().filter_map(|image| ImageRef::parse(image)).collect()
}

pub(super) async fn load(db: &DbHandle) -> RunningImages {
    let (runners, clusters) =
        tokio::join!(db.query_single_readonly(IMAGES_SQL), db.query_single_readonly(UNREAD_CLUSTERS_SQL));
    let Ok(runners) = runners else {
        return RunningImages::default();
    };
    RunningImages {
        read: true,
        unread_clusters: clusters.map(|found| found.rows.iter().map(|row| cell_str(row, 0)).collect()).unwrap_or_default(),
        runners: runners
            .rows
            .iter()
            .map(|row| Runner {
                id: cell_str(row, 0),
                name: cell_str(row, 1),
                resource_type: cell_str(row, 2),
                images: refs(&cell_str(row, 3)),
                namespace: cell_str(row, 4),
                starters: refs(&cell_str(row, 5)),
            })
            .collect(),
    }
}

impl RunningImages {
    /// Every image that runs, as a scan names it.
    pub(super) fn targets(&self) -> BTreeSet<String> {
        self.runners.iter().flat_map(|runner| runner.images.iter().chain(&runner.starters)).map(ImageRef::target).collect()
    }

    /// The resources that run `image`, as the screen shows them.
    pub(super) fn of(&self, image: &str, public: &HashSet<&str>) -> Vec<Value> {
        // The programs of a machine or web app run in that machine or web app.
        if let Some(id) = image.strip_prefix("resource://") {
            let id = id.trim_end_matches(super::defender_software::MARK);
            let kind = if id.contains("/microsoft.web/") { "compute.web-app" } else if id.contains("/virtualmachinescalesets/") { "compute.vm-scale-set" } else { "compute.vm" };
            return vec![json!({
                "id": id, "name": id.rsplit('/').next(), "type": kind, "namespace": "",
                "internet": public.iter().any(|open| open.eq_ignore_ascii_case(id)), "start_only": false,
            })];
        }
        let Some(wanted) = ImageRef::parse(image) else {
            return Vec::new();
        };
        let among = |images: &[ImageRef]| images.iter().any(|image| image.is_same(&wanted));
        self.runners
            .iter()
            .filter_map(|runner| {
                let running = among(&runner.images);
                (running || among(&runner.starters)).then_some((runner, !running))
            })
            .map(|(runner, start_only)| {
                // Nobody reaches a container that ends before the application starts.
                let internet = !start_only && public.contains(runner.id.as_str());
                json!({
                    "id": runner.id, "name": runner.name, "type": runner.resource_type,
                    "namespace": runner.namespace, "internet": internet, "start_only": start_only,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: &str, b: &str) -> bool {
        ImageRef::parse(a).zip(ImageRef::parse(b)).is_some_and(|(a, b)| a.is_same(&b))
    }

    #[test]
    fn an_image_that_only_starts_a_resource_is_told_apart_and_not_exposed() {
        let runner = Runner {
            id: String::from("id-web"),
            name: String::from("web"),
            resource_type: String::from("kubernetes.deployment"),
            namespace: String::from("shop"),
            images: refs(r#"["reg.example/web:1"]"#),
            starters: refs(r#"["reg.example/setup:1", "reg.example/web:1"]"#),
        };
        let running = RunningImages { runners: vec![runner], read: true, unread_clusters: Vec::new() };
        let of = |image: &str| running.of(image, &HashSet::from(["id-web"]));
        assert_eq!((&of("reg.example/web:1")[0]["start_only"], &of("reg.example/web:1")[0]["internet"]), (&json!(false), &json!(true)));
        assert_eq!((&of("reg.example/setup:1")[0]["start_only"], &of("reg.example/setup:1")[0]["internet"]), (&json!(true), &json!(false)));
        assert!(of("reg.example/other:1").is_empty());
    }

    #[test]
    fn an_image_is_the_same_only_with_its_repository_and_its_digest_or_tag() {
        let one = format!("reg.example/app@sha256:{}", "1".repeat(64));
        assert!(same("registry://reg.example/app:1", "reg.example/app:1"));
        assert!(same("reg.example:5000/app", "reg.example:5000/app:latest"));
        assert!(same("nginx", "docker.io/library/nginx:latest"));
        assert!(same(&format!("registry://{one}"), &one.replace("app@", "app:7@")));
        assert!(same("DOCKER|reg.example/app:1", "reg.example/app:1"));
        assert!(!same("reg.example/app:1", "reg.example/app:2"));
        assert!(!same("reg.example/app:1", "other.example/app:1"));
        // Nobody knows which digest the tag has now.
        assert!(!same("reg.example/app:1", &one));
        assert!(ImageRef::parse("PYTHON|3.12").is_none());
        assert!(ImageRef::parse("").is_none());
    }
}
