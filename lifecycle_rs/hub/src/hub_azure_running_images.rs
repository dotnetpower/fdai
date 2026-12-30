// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The images that really run in the Container Apps of an installation.
//!
//! When Azure refuses a change, `az containerapp list` names the image that never started, while the
//! previous revision keeps running. The Hub must show the version of the running one.

use crate::hub_azure_update::run_az_stdout;
use serde_json::Value;

/// Position, resource group, name and running revision of each app whose last change Azure refused.
fn refused_apps(apps: &[Value]) -> Vec<(usize, [String; 3])> {
    let text = |app: &Value, path: &str| app.pointer(path).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    apps.iter()
        .enumerate()
        .filter(|(_, app)| text(app, "/properties/provisioningState").eq_ignore_ascii_case("failed"))
        .map(|(i, app)| (i, ["/resourceGroup", "/name", "/properties/latestReadyRevisionName"].map(|path| text(app, path))))
        .collect()
}

/// Puts the containers of the running revision into `app`. Without them the images lose their version,
/// because an unknown version is better than one that does not run.
fn set_running(app: &mut Value, containers: Option<Value>) {
    let Some(template) = app.pointer_mut("/properties/template/containers") else {
        return;
    };
    if let Some(running) = containers.filter(|c| c.as_array().is_some_and(|list| !list.is_empty())) {
        *template = running;
        return;
    }
    for container in template.as_array_mut().into_iter().flatten() {
        if let Some(image) = container.get("image").and_then(Value::as_str) {
            let path = image.split('@').next().unwrap_or_default();
            let name_start = path.rfind('/').map_or(0, |i| i + 1);
            let end = path[name_start..].find(':').map_or(path.len(), |i| name_start + i);
            container["image"] = Value::from(&path[..end]);
        }
    }
}

/// `raw` from `az containerapp list -o json`, with the images that run instead of refused ones.
pub(crate) async fn with_running_images(raw: String, subscription: &str) -> String {
    let Ok(Value::Array(mut apps)) = serde_json::from_str::<Value>(&raw) else {
        return raw;
    };
    let refused = refused_apps(&apps);
    if refused.is_empty() {
        return raw;
    }
    for (index, [group, name, revision]) in refused {
        let mut containers = None;
        if ![&group, &name, &revision].iter().any(|value| value.is_empty()) {
            let args = [
                "containerapp", "revision", "show", "-g", &group, "-n", &name, "--revision", &revision, "--subscription", subscription,
                "--query", "properties.template.containers", "-o", "json", "--only-show-errors",
            ];
            containers = run_az_stdout(&args, 25).await.ok().and_then(|out| serde_json::from_str(&out).ok());
        }
        set_running(&mut apps[index], containers);
    }
    Value::Array(apps).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub_azure_update_resources::parse_apps;
    use serde_json::json;

    fn app(state: &str) -> Value {
        json!({"resourceGroup": "rg", "name": "x-core", "properties": {
            "provisioningState": state, "latestReadyRevisionName": "x-core--1",
            "template": {"containers": [{"image": "reg.example.com:443/fdai-core-control-plane:0.7.8"}]},
        }})
    }

    fn shown(app: &Value) -> (String, Option<String>) {
        let row = parse_apps(&json!([app]).to_string()).remove(0);
        (row.component, row.version)
    }

    #[test]
    fn only_a_refused_app_is_read_again() {
        let refused = refused_apps(&[app("Succeeded"), app("Failed"), app("InProgress")]);
        assert_eq!(refused, [(1, ["rg", "x-core", "x-core--1"].map(String::from))]);
    }

    #[test]
    fn a_refused_app_shows_the_version_that_runs() {
        let mut refused = app("Failed");
        set_running(&mut refused, Some(json!([{"image": "reg.example.com:443/fdai-core-control-plane:0.7.1"}])));
        assert_eq!(shown(&refused), ("core-control-plane".into(), Some("0.7.1".into())));
    }

    #[test]
    fn an_unreadable_revision_shows_no_version_instead_of_the_refused_one() {
        for containers in [None, Some(json!([])), Some(json!(null))] {
            let mut refused = app("Failed");
            set_running(&mut refused, containers);
            assert_eq!(shown(&refused), ("core-control-plane".into(), None));
        }
    }
}
