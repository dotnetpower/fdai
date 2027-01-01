// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Gives a container app that hardly works a smaller size, half of what it has now.

use serde_json::{json, Value};

/// Azure sells the consumption plan in these steps, each with twice as many gigabytes of memory.
const STEP: f64 = 0.25;

/// The size of the only container, and what would make a smaller one a matter for a person.
#[must_use]
pub fn state(properties: &Value) -> Option<Value> {
    let containers = properties["template"]["containers"].as_array()?;
    let size = containers.first().map(|one| &one["resources"]).unwrap_or(&Value::Null);
    let profile = properties["workloadProfileName"].as_str().unwrap_or("");
    Some(json!({
        // Azure writes 1 and 1.0 for the same size.
        "cpu": size["cpu"].as_f64(),
        "memory": size["memory"],
        "containers": containers.len(),
        "shared_plan": profile.is_empty() || profile.eq_ignore_ascii_case("consumption"),
        "one_revision": !properties["configuration"]["activeRevisionsMode"].as_str().unwrap_or("").eq_ignore_ascii_case("multiple"),
    }))
}

fn gigabytes(memory: &Value) -> Option<f64> {
    memory.as_str()?.strip_suffix("Gi")?.trim().parse().ok()
}

/// Half the size, rounded up. `None` means that there is no smaller one.
///
/// # Errors
/// Returns a stable code when nobody can tell which smaller size fits.
pub fn goal(current: &Value) -> Result<Option<Value>, &'static str> {
    if current["containers"] != 1 {
        return Err("the_app_has_several_containers");
    }
    if current["shared_plan"] != true {
        return Err("the_app_has_machines_of_its_own");
    }
    // A new size makes a new revision, and the requests would stay with the old one.
    if current["one_revision"] != true {
        return Err("the_app_keeps_several_revisions");
    }
    let (Some(cpu), Some(memory)) = (current["cpu"].as_f64(), gigabytes(&current["memory"])) else {
        return Err("the_resource_shows_no_size");
    };
    if (memory - 2.0 * cpu).abs() > 0.001 {
        return Err("the_app_has_an_unusual_size");
    }
    let half = (cpu / 2.0 / STEP).ceil() * STEP;
    Ok((half < cpu).then(|| json!({"cpu": half, "memory": format!("{}Gi", half * 2.0)})))
}

#[must_use]
pub fn restored(before: &Value) -> Value {
    json!({"cpu": before["cpu"], "memory": before["memory"]})
}

/// The list of containers with the new size. Azure replaces the whole list.
#[must_use]
pub fn containers(app: &Value, value: &Value) -> Option<Value> {
    let mut containers = app["properties"]["template"]["containers"].clone();
    let only = containers.as_array_mut().filter(|all| all.len() == 1)?.first_mut()?;
    only["resources"]["cpu"] = value["cpu"].clone();
    only["resources"]["memory"] = value["memory"].clone();
    // Azure derives the disk from the size and refuses an old value.
    only["resources"].as_object_mut()?.remove("ephemeralStorage");
    Some(containers)
}

#[must_use]
pub fn in_words(value: &Value) -> String {
    match (value["cpu"].as_f64(), value["memory"].as_str()) {
        (Some(cpu), Some(memory)) => format!("{cpu} CPU and {memory}"),
        _ => String::from("unknown"),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn app(cpu: f64, memory: &str) -> Value {
        json!({"configuration": {"activeRevisionsMode": "Single"}, "workloadProfileName": "Consumption",
            "template": {"containers": [{"name": "web", "image": "i", "env": [{"name": "A"}],
                "resources": {"cpu": cpu, "memory": memory, "ephemeralStorage": "2Gi"}}]}})
    }

    #[test]
    fn an_app_gets_half_its_size_and_everything_else_stays() {
        let half = |cpu, memory| goal(&state(&app(cpu, memory)).expect("state"));
        assert_eq!(half(1.0, "2Gi"), Ok(Some(json!({"cpu": 0.5, "memory": "1Gi"}))));
        assert_eq!(half(0.75, "1.5Gi"), Ok(Some(json!({"cpu": 0.5, "memory": "1Gi"}))));
        assert_eq!(half(0.5, "1Gi"), Ok(Some(json!({"cpu": 0.25, "memory": "0.5Gi"}))));
        assert_eq!(half(0.25, "0.5Gi"), Ok(None), "there is no smaller size");
        assert_eq!(half(1.0, "4Gi"), Err("the_app_has_an_unusual_size"));
        let whole = json!({"properties": app(1.0, "2Gi")});
        let sent = containers(&whole, &json!({"cpu": 0.5, "memory": "1Gi"})).expect("containers");
        assert_eq!(sent, json!([{"name": "web", "image": "i", "env": [{"name": "A"}],
            "resources": {"cpu": 0.5, "memory": "1Gi"}}]));
    }

    #[test]
    fn an_app_that_is_more_than_one_container_stays_as_it_is() {
        let with = |pointer: &str, value: Value| {
            let mut properties = app(1.0, "2Gi");
            *properties.pointer_mut(pointer).expect("field") = value;
            goal(&state(&properties).expect("state"))
        };
        assert_eq!(with("/template/containers", json!([{}, {}])), Err("the_app_has_several_containers"));
        assert_eq!(with("/workloadProfileName", json!("D4")), Err("the_app_has_machines_of_its_own"));
        assert_eq!(with("/configuration/activeRevisionsMode", json!("Multiple")), Err("the_app_keeps_several_revisions"));
    }
}
