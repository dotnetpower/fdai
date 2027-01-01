// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Returning an app in an AKS cluster to one of its earlier versions.
//!
//! Kubernetes keeps each earlier version of a Deployment as a ReplicaSet with the same settings. The way
//! back writes those settings into the Deployment, as `kubectl rollout undo` does, and Kubernetes replaces
//! the copies step by step. The settings can hold secrets in plain text, so a record has only their
//! fingerprint and the images.

use crate::revision::replacing;
use crate::workload::{is_noticed, Workload};
use serde_json::{json, Map, Value};

pub const ROLLBACK: &str = "ops.rollback-kubernetes-rollout";
/// Kubernetes adds this to the settings of a ReplicaSet itself.
const HASH: &str = "pod-template-hash";
/// Kubernetes counts the versions of an app here.
const NUMBER: &str = "deployment.kubernetes.io/revision";
/// A tool with one of these marks writes its own version again, often within a minute.
const DEPLOYED_BY: &[(&str, &str)] = &[
    ("kustomize.toolkit.fluxcd.io/name", "Flux"),
    ("helm.toolkit.fluxcd.io/name", "Flux"),
    ("argocd.argoproj.io/tracking-id", "Argo CD"),
    ("argocd.argoproj.io/instance", "Argo CD"),
];

/// Whether this can be the name of an earlier version of the app at `resource`.
#[must_use]
pub fn is_of(resource: &str, version: &str) -> bool {
    let Some(app) = Workload::of(resource) else {
        return false;
    };
    let hash = version.strip_prefix(app.name).and_then(|rest| rest.strip_prefix('-'));
    version.len() <= 253
        && hash.is_some_and(|hash| !hash.is_empty() && hash.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
}

/// The settings of the copies without what Kubernetes adds, or `None` when they are missing.
fn settings(of: &Value) -> Option<Value> {
    let mut template = without_nulls(&of["spec"]["template"]);
    template["spec"]["containers"].as_array()?;
    if let Some(labels) = template["metadata"]["labels"].as_object_mut() {
        labels.remove(HASH);
    }
    Some(template)
}

/// An empty field and a missing one mean the same.
fn without_nulls(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let kept = fields.iter().filter(|(_, value)| !value.is_null());
            kept.map(|(name, value)| (name.clone(), without_nulls(value))).collect::<Map<_, _>>().into()
        }
        Value::Array(items) => items.iter().map(without_nulls).collect(),
        other => other.clone(),
    }
}

/// Writes the value with its names in order, so equal settings always give the same text.
fn ordered(value: &Value, out: &mut String) {
    match value {
        Value::Object(fields) => {
            let mut names: Vec<&String> = fields.keys().collect();
            names.sort_unstable();
            for name in names {
                out.push_str(&format!("{{{name:?}:"));
                ordered(&fields[name], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            items.iter().for_each(|item| {
                ordered(item, out);
                out.push(',');
            });
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// A fingerprint of what the copies run. Two versions with the same settings have the same one.
fn fingerprint(of: &Value) -> Option<String> {
    let mut text = String::new();
    ordered(&settings(of)?, &mut text);
    // FNV-1a: it only has to tell the few versions of one app apart.
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    Some(format!("{hash:016x}"))
}

fn images(of: &Value) -> Vec<Value> {
    let all = of["spec"]["template"]["spec"]["containers"].as_array();
    all.into_iter().flatten().map(|container| container["image"].clone()).collect()
}

fn version(of: &Value) -> Option<Value> {
    Some(json!({"version": fingerprint(of)?, "images": images(of)}))
}

fn deployed_by(app: &Value) -> Option<&'static str> {
    let marks = ["labels", "annotations"].map(|part| &app["metadata"][part]);
    DEPLOYED_BY.iter().find(|(mark, _)| marks.iter().any(|part| part[*mark].is_string())).map(|(_, tool)| *tool)
}

/// Whether the ReplicaSet belongs to this app and not to another one with a similar name.
fn belongs(app: &Value, set: &Value) -> bool {
    let id = &app["metadata"]["uid"];
    let owners = set["metadata"]["ownerReferences"].as_array();
    id.is_string() && owners.is_some_and(|owners| owners.iter().any(|owner| &owner["uid"] == id && owner["controller"] == true))
}

/// What the executor has to know before the change. `target` is the version that a person named.
#[must_use]
pub fn state(app: &Value, sets: &[Value], target: &str) -> Option<Value> {
    let mut value = version(app)?;
    let named = sets.iter().find(|set| belongs(app, set) && set["metadata"]["name"] == target);
    value["target"] = json!(named.and_then(version));
    value["paused"] = json!(app["spec"]["paused"] == true);
    value["deployed_by"] = json!(deployed_by(app));
    Some(value)
}

/// What another identity sees in the app afterwards. `Null` while the cluster is still at it, or when
/// copies do not start.
#[must_use]
pub fn seen(app: &Value) -> Value {
    if crate::workload::has_rolled_out(app) { json!(version(app)) } else { Value::Null }
}

/// The value to reach, see [`crate::change::Change::goal`].
///
/// # Errors
/// Returns a stable code when the app cannot return to this version.
pub fn goal(current: &Value) -> Result<Option<Value>, &'static str> {
    if !current["version"].is_string() {
        return Err("the_app_shows_no_version");
    }
    let target = &current["target"];
    if !target["version"].is_string() {
        return Err("the_version_is_gone");
    }
    if current["paused"] == true {
        return Err("the_rollout_is_paused");
    }
    if current["deployed_by"].is_string() {
        return Err("a_deployment_tool_would_take_it_back");
    }
    Ok((target["version"] != current["version"]).then(|| target.clone()))
}

#[must_use]
pub fn restored(before: &Value) -> Value {
    json!({"version": before["version"], "images": before["images"]})
}

/// Where the cluster lists the versions of the app. A namespace can hold too many of them to read all.
#[must_use]
pub fn list_path(namespace: &str, app: &Value) -> String {
    let labels = app["spec"]["selector"]["matchLabels"].as_object();
    let pair = |(name, value): (&String, &Value)| {
        let plain = |text: &str| text.chars().filter(|c| c.is_ascii_alphanumeric() || "._-/".contains(*c)).collect::<String>();
        format!("{}%3D{}", plain(name).replace('/', "%2F"), plain(value.as_str().unwrap_or("")))
    };
    let pairs: Vec<String> = labels.into_iter().flatten().map(pair).collect();
    format!("/apis/apps/v1/namespaces/{namespace}/replicasets?labelSelector={}", pairs.join("%2C"))
}

/// The change that gives the app the settings of the version in `value`, or `None` when Kubernetes does
/// not keep that version any more. The cluster refuses it when somebody changed the app meanwhile.
#[must_use]
pub fn to_send(app: &Value, sets: &[Value], value: &Value) -> Option<Value> {
    let wanted = value["version"].as_str()?;
    let earlier = sets.iter().find(|set| belongs(app, set) && fingerprint(set).as_deref() == Some(wanted))?;
    Some(json!({"metadata": {"resourceVersion": app["metadata"]["resourceVersion"]},
        "spec": {"template": replacing(&app["spec"]["template"], &settings(earlier)?)}}))
}

fn short(image: &Value) -> String {
    let image = image.as_str().unwrap_or("?");
    match image.split_once("@sha256:") {
        Some((name, digest)) => format!("{name}@{}", digest.get(..12).unwrap_or(digest)),
        None => image.to_string(),
    }
}

/// The value as a person reads it.
#[must_use]
pub fn in_words(value: &Value) -> String {
    let images: Vec<String> = value["images"].as_array().into_iter().flatten().map(short).collect();
    if images.is_empty() { String::from("unknown") } else { images.join(", ") }
}

/// The versions that a person can choose from, the newest first, in the form of
/// [`crate::revision::overview`].
#[must_use]
pub fn overview(app: &Value, sets: &[Value]) -> Value {
    let now = fingerprint(app);
    let number = |set: &Value| set["metadata"]["annotations"][NUMBER].as_str().and_then(|n| n.parse::<i64>().ok()).unwrap_or(0);
    let mut known: Vec<&Value> = sets.iter().filter(|set| belongs(app, set) && fingerprint(set).is_some()).collect();
    known.sort_by_key(|set| std::cmp::Reverse(number(set)));
    let tool = deployed_by(app);
    let open = app["spec"]["paused"] != true && tool.is_none();
    let all: Vec<Value> = known.iter().map(|set| {
        let runs = fingerprint(set) == now;
        json!({"name": set["metadata"]["name"], "created": set["metadata"]["creationTimestamp"], "images": images(set),
            "share": if runs { 100 } else { 0 }, "fits": open && !runs})
    }).collect();
    let previous = all.iter().find(|one| one["fits"] == true).map(|one| one["name"].clone());
    let waits = !crate::workload::has_rolled_out(app) && is_noticed(app);
    json!({
        "mode": "Cluster", "deployed_by": tool, "paused": app["spec"]["paused"] == true,
        "waiting": all.iter().find(|one| waits && one["share"] == 100).map(|one| one["name"].clone()),
        "previous": previous, "revisions": all,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const APP: &str = "scope-0/resource-group/rg/providers/microsoft.containerservice/managedclusters/aks/namespaces/shop/deployments/web";

    fn template(image: &str, more: Value) -> Value {
        let mut container = json!({"name": "web", "image": image});
        for (name, value) in more.as_object().cloned().unwrap_or_default() {
            container[name] = value;
        }
        json!({"metadata": {"labels": {"app": "web"}, "creationTimestamp": null}, "spec": {"containers": [container]}})
    }

    fn app(template: Value) -> Value {
        json!({"metadata": {"uid": "u-1", "generation": 3}, "spec": {"replicas": 2, "template": template},
            "status": {"observedGeneration": 3, "replicas": 2, "updatedReplicas": 2, "availableReplicas": 2}})
    }

    fn set(name: &str, number: i64, owner: &str, mut template: Value) -> Value {
        template["metadata"]["labels"][HASH] = json!("5d4f");
        json!({"metadata": {"name": name, "annotations": {NUMBER: number.to_string()}, "creationTimestamp": "2026-12-10T00:00:00Z",
            "ownerReferences": [{"uid": owner, "controller": true}]}, "spec": {"template": template}})
    }

    fn sets() -> Vec<Value> {
        vec![
            set("web-a", 1, "u-1", template("web:1", json!({"env": [{"name": "KEY", "value": "secret-1"}]}))),
            set("web-b", 2, "u-1", template("web:2", json!({"args": ["--new"]}))),
            set("web-c", 3, "u-2", template("other:1", json!({}))),
        ]
    }

    #[test]
    fn an_app_returns_to_the_settings_of_an_earlier_version_and_back() {
        let (now, all) = (app(template("web:2", json!({"args": ["--new"]}))), sets());
        let before = state(&now, &all, "web-a").expect("state");
        let next = goal(&before).expect("goal").expect("another version");
        assert_eq!(next["images"], json!(["web:1"]));
        assert!(!before.to_string().contains("secret-1"), "settings stay out of the record: {before}");
        let sent = to_send(&now, &all, &next).expect("kept");
        assert_eq!(sent["spec"]["template"]["spec"]["containers"][0]["env"][0]["value"], "secret-1");
        assert!(sent["spec"]["template"]["metadata"]["labels"].get(HASH).is_none());

        let later = app(sets()[0]["spec"]["template"].clone());
        assert_eq!(seen(&later), next);
        assert_eq!(goal(&state(&later, &all, "web-a").expect("state")), Ok(None));
        let back = to_send(&later, &all, &restored(&before)).expect("kept");
        assert_eq!(back["spec"]["template"]["spec"]["containers"][0]["image"], "web:2");
        let labelled = json!({"spec": {"selector": {"matchLabels": {"app": "web", "example.com/part": "front"}}}});
        assert_eq!(list_path("shop", &labelled), "/apis/apps/v1/namespaces/shop/replicasets?labelSelector=app%3Dweb%2Cexample.com%2Fpart%3Dfront");
        assert!(to_send(&later, &all[2..], &next).is_none(), "the version of another app is none of ours");
    }

    #[test]
    fn a_field_that_only_the_newer_version_has_goes_away() {
        let mut newer = template("web:2", json!({}));
        newer["metadata"]["annotations"] = json!({"note": "x"});
        newer["spec"]["priorityClassName"] = json!("high");
        let sent = to_send(&app(newer), &sets(), &json!(version(&sets()[0]))).expect("kept");
        let sent = &sent["spec"]["template"];
        assert!(sent["spec"]["priorityClassName"].is_null() && sent["metadata"]["annotations"].is_null(), "{sent}");
        assert!(sent["spec"].as_object().expect("fields").contains_key("priorityClassName"), "a merge needs its name");
    }

    #[test]
    fn what_cannot_go_back_says_why() {
        let now = app(template("web:2", json!({"args": ["--new"]})));
        let code = |app: &Value, to: &str| goal(&state(app, &sets(), to).expect("state"));
        assert_eq!(code(&now, "web-x"), Err("the_version_is_gone"));
        assert_eq!(code(&now, "web-c"), Err("the_version_is_gone"));
        let mut paused = now.clone();
        paused["spec"]["paused"] = json!(true);
        assert_eq!(code(&paused, "web-a"), Err("the_rollout_is_paused"));
        let mut flux = now.clone();
        flux["metadata"]["labels"] = json!({"kustomize.toolkit.fluxcd.io/name": "shop"});
        assert_eq!(code(&flux, "web-a"), Err("a_deployment_tool_would_take_it_back"));
        assert_eq!(overview(&flux, &sets())["previous"], Value::Null);
        for (name, fits) in [("web-5d4f", true), ("web", false), ("web-", false), ("api-5d4f", false), ("web-a/../b", false)] {
            assert_eq!(is_of(APP, name), fits, "{name}");
        }
    }

    #[test]
    fn a_person_sees_what_runs_and_what_came_before() {
        let now = app(template("web:2", json!({"args": ["--new"]})));
        let seen = overview(&now, &sets());
        let all = seen["revisions"].as_array().expect("list");
        assert_eq!((&seen["previous"], all.len()), (&json!("web-a"), 2));
        assert_eq!((&all[0]["name"], &all[0]["share"], &all[1]["fits"]), (&json!("web-b"), &json!(100), &json!(true)));
        assert!(!seen.to_string().contains("secret-1"));
        let mut stuck = now;
        stuck["status"]["availableReplicas"] = json!(1);
        assert_eq!(overview(&stuck, &sets())["waiting"], "web-b");
        assert_eq!(super::seen(&stuck), Value::Null);
    }
}
