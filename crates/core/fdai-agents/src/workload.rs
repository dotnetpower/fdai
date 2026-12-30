// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An app inside an AKS cluster: a Kubernetes Deployment.
//!
//! The inventory holds the cluster and not the apps in it. An app is named by the id of its cluster and
//! its own name behind it, so the rules for the environment, for freezes and for locks of the cluster
//! also hold for the app.

use serde_json::{json, Value};

/// The type of an app in a resource path.
pub const DEPLOYMENT: &str = "microsoft.containerservice/managedclusters/namespaces/deployments";
/// The operations that change an app. Azure judges them as data operations of the cluster.
const DATA: &str = "microsoft.containerservice/managedclusters/";
/// A note on the copies of an app: the time of the request that they were started for, in Unix seconds.
/// Kubernetes replaces all copies when it changes, and the same request never changes it twice.
pub const RESTART_NOTE: &str = "fdai.io/restarted-for-request-at";
/// More copies than this are a matter for the owner of the cluster and its node pools.
pub const MOST_REPLICAS: i64 = 100;
/// Namespaces that belong to Kubernetes, to Azure or to the add-ons of a cluster.
const PROTECTED: &[&str] = &[
    "aks-command", "aks-istio-egress", "aks-istio-ingress", "aks-istio-system", "app-routing-system", "azure-arc",
    "calico-apiserver", "calico-system", "dapr-system", "flux-system", "gatekeeper-system", "tigera-operator",
];

/// An app, taken from its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Workload<'a> {
    /// The id of the cluster, as the inventory has it.
    pub cluster: &'a str,
    pub namespace: &'a str,
    pub name: &'a str,
}

impl<'a> Workload<'a> {
    /// Reads an inventory id or an Azure path that names an app.
    #[must_use]
    pub fn of(resource: &'a str) -> Option<Self> {
        let (cluster, inside) = resource.split_once("/namespaces/")?;
        let (namespace, name) = inside.split_once("/deployments/")?;
        let kind = "microsoft.containerservice/managedclusters";
        let known = crate::change::azure_type(cluster) == kind && is_name(namespace, 63) && is_name(name, 253);
        known.then_some(Self { cluster, namespace, name })
    }

    /// Whether the app belongs to the cluster itself. Nobody can ask for a change of it here.
    #[must_use]
    pub fn is_protected(&self) -> bool {
        self.namespace.starts_with("kube-") || PROTECTED.contains(&self.namespace)
    }

    /// The path of the app in the interface of its cluster.
    #[must_use]
    pub fn path(&self) -> String {
        format!("/apis/apps/v1/namespaces/{}/deployments/{}", self.namespace, self.name)
    }
}

/// A name becomes a part of an address, so only what Kubernetes allows is a name.
fn is_name(name: &str, most: usize) -> bool {
    let inside = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || (most > 63 && c == '.');
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    name.len() <= most && name.chars().all(inside) && !name.contains("..") && edge(name.chars().next()) && edge(name.chars().last())
}

/// The id of an app in this cluster, or `None` when a name is not possible.
#[must_use]
pub fn id_of(cluster: &str, namespace: &str, name: &str) -> Option<String> {
    let id = format!("{cluster}/namespaces/{namespace}/deployments/{name}");
    Workload::of(&id).is_some().then_some(id)
}

/// The resource that the inventory holds: the cluster of an app, and every other resource itself.
#[must_use]
pub fn home(resource: &str) -> &str {
    Workload::of(resource).map_or(resource, |app| app.cluster)
}

/// Whether Azure judges the operation by the data actions of a role. A role that may do everything with
/// the cluster can still do nothing with the apps in it.
#[must_use]
pub fn is_data_operation(operation: &str) -> bool {
    let operation = operation.to_ascii_lowercase();
    operation.strip_prefix(DATA).is_some_and(|rest| rest.starts_with("apps/") || rest.starts_with("autoscaling/"))
}

fn number(app: &Value, path: &str) -> i64 {
    app.pointer(path).and_then(Value::as_i64).unwrap_or(0)
}

fn wanted(app: &Value) -> i64 {
    app.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1)
}

/// Whether the cluster has worked through the last change of the app: every copy is a new one and runs.
#[must_use]
pub fn has_rolled_out(app: &Value) -> bool {
    let (wanted, updated) = (wanted(app), number(app, "/status/updatedReplicas"));
    is_noticed(app)
        && updated >= wanted
        && number(app, "/status/replicas") <= updated
        && number(app, "/status/availableReplicas") >= updated
}

/// Whether the cluster has seen the last change of the app at all.
#[must_use]
pub fn is_noticed(app: &Value) -> bool {
    number(app, "/status/observedGeneration") >= number(app, "/metadata/generation")
}

/// What the app shows about a restart that was asked for at `since`.
#[must_use]
pub fn restart_state(app: &Value, since: i64) -> Value {
    let note = app["spec"]["template"]["metadata"]["annotations"][RESTART_NOTE].as_str();
    if wanted(app) == 0 {
        Value::Null
    } else if note.and_then(|at| at.parse::<i64>().ok()).is_some_and(|at| at >= since) {
        json!(crate::change::RESTARTED)
    } else if app["spec"]["paused"] == true {
        json!(PAUSED)
    } else {
        json!("running_since_before_the_request")
    }
}

/// A paused app keeps its old copies whatever changes.
pub const PAUSED: &str = "paused";

/// How many copies the app is told to have, and what else decides about it. `autoscalers` is the list
/// of its namespace.
#[must_use]
pub fn copies(app: &Value, name: &str, autoscalers: &[Value]) -> Value {
    let decides = autoscalers.iter().find(|scaler| {
        let target = &scaler["spec"]["scaleTargetRef"];
        target["kind"] == "Deployment" && target["name"] == name
    });
    json!({"replicas": wanted(app), "autoscaler": decides.map(|scaler| scaler["metadata"]["name"].clone())})
}

/// The copies that really run, once the cluster has worked through the change. `Null` means that it is
/// still at it, or that copies do not start.
#[must_use]
pub fn running_copies(app: &Value) -> Value {
    let (told, exist) = (wanted(app), number(app, "/status/replicas"));
    let run = is_noticed(app) && exist == told && number(app, "/status/availableReplicas") >= told;
    if run { json!({"replicas": told}) } else { Value::Null }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const APP: &str = "scope-0/resource-group/rg/providers/microsoft.containerservice/managedclusters/aks/namespaces/shop/deployments/web";

    #[test]
    fn an_app_is_named_by_its_cluster_and_only_plain_names_are_accepted() {
        let app = Workload::of(APP).expect("app");
        assert_eq!((app.namespace, app.name), ("shop", "web"));
        assert_eq!(home(APP), app.cluster);
        assert_eq!(id_of(app.cluster, "shop", "web").as_deref(), Some(APP));
        assert_eq!(crate::change::azure_type(APP), DEPLOYMENT);
        assert_eq!(app.path(), "/apis/apps/v1/namespaces/shop/deployments/web");
        for (space, name) in [("shop", "a/../../secrets/x"), ("shop", "web?x=1"), ("Shop", "web"), ("", "web"), ("shop", ""), ("a.b", "web"), ("shop", "-web"), ("shop", "a..b")] {
            assert_eq!(id_of(app.cluster, space, name), None, "{space} {name}");
        }
        // Only a cluster has apps.
        let vm = "scope-0/resource-group/rg/providers/microsoft.compute/virtualmachines/vm";
        assert_eq!(id_of(vm, "shop", "web"), None);
        assert_eq!(home(vm), vm);
    }

    #[test]
    fn the_apps_of_the_cluster_itself_are_protected() {
        let cluster = home(APP);
        for (space, protected) in [("kube-system", true), ("gatekeeper-system", true), ("shop", false), ("default", false)] {
            let id = id_of(cluster, space, "web").expect("id");
            assert_eq!(Workload::of(&id).expect("app").is_protected(), protected, "{space}");
        }
    }

    #[test]
    fn a_rollout_is_over_only_when_every_copy_is_new_and_runs() {
        let app = |generation: i64, status: Value| json!({"metadata": {"generation": generation}, "spec": {"replicas": 3}, "status": status});
        let done = json!({"observedGeneration": 2, "replicas": 3, "updatedReplicas": 3, "availableReplicas": 3});
        assert!(has_rolled_out(&app(2, done.clone())));
        assert!(!has_rolled_out(&app(3, done.clone())), "the cluster has not seen the change yet");
        for (part, value) in [("updatedReplicas", 2), ("replicas", 4), ("availableReplicas", 2)] {
            let mut status = done.clone();
            status[part] = json!(value);
            assert!(!has_rolled_out(&app(2, status)), "{part}");
        }
    }

    #[test]
    fn a_copy_that_does_not_start_is_no_result() {
        let app = |told: i64, exist: i64, run: i64| json!({"spec": {"replicas": told}, "status": {"replicas": exist, "availableReplicas": run}});
        assert_eq!(running_copies(&app(3, 3, 3)), json!({"replicas": 3}));
        assert_eq!(running_copies(&app(3, 3, 2)), Value::Null);
        assert_eq!(running_copies(&app(2, 3, 3)), Value::Null, "one copy is still leaving");
    }
}
