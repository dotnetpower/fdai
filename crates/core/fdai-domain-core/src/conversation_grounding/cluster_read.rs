// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What may be read inside a Kubernetes cluster for one question: fixed kinds of objects and the lines of
//! one pod. Secrets, configuration maps and service accounts are no kind of this list.

use serde_json::{json, Value};

/// A kind that may be read: its plural name, the path of its interface, and whether it is in a namespace.
pub const OBJECTS: [(&str, &str, bool); 22] = [
    ("pods", "/api/v1", true),
    ("events", "/api/v1", true),
    ("services", "/api/v1", true),
    ("endpoints", "/api/v1", true),
    ("persistentvolumeclaims", "/api/v1", true),
    ("resourcequotas", "/api/v1", true),
    ("limitranges", "/api/v1", true),
    ("nodes", "/api/v1", false),
    ("namespaces", "/api/v1", false),
    ("persistentvolumes", "/api/v1", false),
    ("deployments", "/apis/apps/v1", true),
    ("statefulsets", "/apis/apps/v1", true),
    ("daemonsets", "/apis/apps/v1", true),
    ("replicasets", "/apis/apps/v1", true),
    ("jobs", "/apis/batch/v1", true),
    ("cronjobs", "/apis/batch/v1", true),
    ("horizontalpodautoscalers", "/apis/autoscaling/v2", true),
    ("poddisruptionbudgets", "/apis/policy/v1", true),
    ("ingresses", "/apis/networking.k8s.io/v1", true),
    ("networkpolicies", "/apis/networking.k8s.io/v1", true),
    ("podusage", "/apis/metrics.k8s.io/v1beta1", true),
    ("nodeusage", "/apis/metrics.k8s.io/v1beta1", false),
];

/// Lines of one pod that one read gives at most.
const MAX_LINES: i64 = 400;

/// A name of Kubernetes. It becomes a part of an address, so nothing else is let through.
fn name_of(read: &Value, key: &str) -> Result<String, String> {
    let name = read[key].as_str().unwrap_or("").trim();
    let plain = name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.'));
    let edges = |c: Option<char>| c.is_none_or(|c| c.is_ascii_alphanumeric());
    if name.len() > 253 || !plain || name.contains("..") || !edges(name.chars().next()) || !edges(name.chars().last()) {
        return Err(format!("{key} must be a plain name of Kubernetes"));
    }
    Ok(name.to_string())
}

/// Binds one read of a cluster. `target` was already checked.
///
/// # Errors
/// Says in words what was wrong.
pub fn checked_cluster_read(read: &Value, target: &str) -> Result<Value, String> {
    let what = match read["what"].as_str().unwrap_or("").trim() {
        "" | "state" => "state",
        "list" => "list",
        "logs" => "logs",
        _ => return Err(String::from("what must be state, list or logs")),
    };
    let (namespace, name) = (name_of(read, "namespace")?, name_of(read, "name")?);
    let mut out = json!({"target": target, "what": what, "namespace": namespace, "name": name});
    match what {
        "list" => {
            let asked = read["object"].as_str().unwrap_or("").trim().to_ascii_lowercase();
            let Some((object, _, in_namespace)) = OBJECTS.into_iter().find(|(object, _, _)| *object == asked) else {
                return Err(format!("object must be one of: {}", OBJECTS.map(|o| o.0).join(", ")));
            };
            if in_namespace && !name.is_empty() && namespace.is_empty() {
                return Err(String::from("one object by its name needs its namespace too"));
            }
            out["object"] = json!(object);
            if !in_namespace {
                out["namespace"] = json!("");
            }
        }
        "logs" => {
            if namespace.is_empty() || name.is_empty() {
                return Err(String::from("logs needs the namespace and the full name of one pod. List the pods first"));
            }
            let contains: String = read["contains"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(100).collect();
            out["container"] = json!(name_of(read, "container")?);
            out["previous"] = json!(read["previous"] == true);
            out["contains"] = json!(contains.trim());
            out["lines"] = json!(read["lines"].as_i64().unwrap_or(120).clamp(1, MAX_LINES));
        }
        _ => {}
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_kinds_without_secrets_and_plain_names_are_read() {
        let ask = |read: Value| checked_cluster_read(&read, "aks");
        assert_eq!(ask(json!({})).expect("state")["what"], "state");
        assert!(ask(json!({"what": "list", "object": "Pods"})).is_ok());
        for object in ["secrets", "configmaps", "serviceaccounts", "pods/exec", "../secrets", ""] {
            assert!(ask(json!({"what": "list", "object": object})).is_err(), "{object}");
        }
        for bad in ["a/../secrets", "a?x=1", "A b", "..", "-a", "a%2f"] {
            assert!(ask(json!({"what": "list", "object": "pods", "namespace": bad})).is_err(), "{bad}");
            assert!(ask(json!({"what": "logs", "namespace": "shop", "name": bad})).is_err(), "{bad}");
        }
        assert!(ask(json!({"what": "exec"})).is_err());
        assert!(ask(json!({"what": "list", "object": "pods", "name": "web"})).is_err());
        assert_eq!(ask(json!({"what": "list", "object": "nodes", "namespace": "x", "name": "n1"})).expect("node")["namespace"], "");
    }

    #[test]
    fn logs_name_one_pod_and_stay_short() {
        assert!(checked_cluster_read(&json!({"what": "logs", "name": "web"}), "aks").is_err());
        let read = checked_cluster_read(&json!({"what": "logs", "namespace": "shop", "name": "web-1", "lines": 90000, "previous": true}), "aks").expect("logs");
        assert_eq!((&read["lines"], &read["previous"], &read["container"]), (&json!(MAX_LINES), &json!(true), &json!("")));
    }
}
