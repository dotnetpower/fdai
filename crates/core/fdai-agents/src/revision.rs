// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Returning a container app to one of its earlier revisions.
//!
//! An app in the single revision mode always serves its newest revision, so the way back is a new
//! revision with the settings of the earlier one. Azure keeps the old one serving until the new one is
//! ready. An app in the multiple revision mode divides its requests by name, so there the requests move.

use serde_json::{json, Map, Value};

pub const ROLLBACK: &str = "ops.rollback-container-app";
/// The parameter with the full name of the revision, such as `web--0000012`.
pub const REVISION: &str = "revision";

/// Every copy that FDAI makes has this in its name, then the version, then the time.
const COPY: &str = "fdai-";
const VERSION_CHARS: usize = 8;
/// A new revision that is not ready after this time will not be. It is shorter than the time box of the
/// action, so the undo starts with an app that Azure no longer works on.
pub const READY_WITHIN_S: i64 = 240;

/// The name of the app as a revision name starts with it.
fn app_and_suffix(revision: &str) -> Option<(&str, &str)> {
    revision.split_once("--")
}

/// Whether this is the name of a revision of the app at `resource`.
#[must_use]
pub fn is_of(resource: &str, revision: &str) -> bool {
    let app = resource.rsplit('/').next().unwrap_or("");
    let plain = |text: &str| {
        !text.is_empty() && text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    revision.len() <= 80
        && app_and_suffix(revision).is_some_and(|(of, suffix)| of.eq_ignore_ascii_case(app) && plain(of) && plain(suffix))
}

/// The version in the name of a copy, or `None` for a revision that somebody else made.
fn copied(revision: &str) -> Option<&str> {
    let (version, made) = app_and_suffix(revision)?.1.strip_prefix(COPY)?.split_once('-')?;
    let hex = version.len() == VERSION_CHARS && version.chars().all(|c| c.is_ascii_hexdigit());
    (hex && !made.is_empty() && made.chars().all(|c| c.is_ascii_alphanumeric())).then_some(version)
}

/// What a revision runs. A copy has the same version as the revision that it was made from. A name of
/// Azure has a short limit, so the version is a short number and not the name itself.
#[must_use]
pub fn version_of(revision: &str) -> String {
    if let Some(version) = copied(revision) {
        return version.to_string();
    }
    let hash = revision.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    format!("{hash:08x}")
}

/// The last part of the name of a new copy. Azure refuses a name that it already used.
#[must_use]
pub fn copy_suffix(version: &str, now_s: u64) -> String {
    let (mut left, mut time) = (now_s, Vec::new());
    while left > 0 {
        time.push(char::from_digit(u32::try_from(left % 36).unwrap_or(0), 36).unwrap_or('0'));
        left /= 36;
    }
    format!("{COPY}{version}-{}", time.iter().rev().collect::<String>())
}

fn mode(properties: &Value) -> &str {
    // Azure uses the single mode when nobody chose one.
    properties["configuration"]["activeRevisionsMode"].as_str().unwrap_or("Single")
}

fn is_single(properties: &Value) -> bool {
    mode(properties).eq_ignore_ascii_case("Single")
}

/// Who gets which part of the requests. An entry without a label and without requests says nothing.
fn traffic(properties: &Value) -> Vec<Value> {
    let entries = properties["configuration"]["ingress"]["traffic"].as_array();
    let mut all: Vec<Value> = entries
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let latest = entry["latestRevision"] == true;
            let name = if latest { &properties["latestRevisionName"] } else { &entry["revisionName"] };
            let weight = entry["weight"].as_i64().unwrap_or(0);
            let label = entry["label"].as_str().filter(|label| !label.is_empty());
            (weight > 0 || label.is_some())
                .then(|| json!({"revision": name, "latest": latest, "weight": weight, "label": label}))
        })
        .collect();
    all.sort_by_key(|entry| (entry["revision"].to_string(), entry["latest"] == true));
    all
}

/// What the app serves now, from its own properties. `None` when they do not say it.
#[must_use]
pub fn state(properties: &Value) -> Option<Value> {
    let configuration = properties["configuration"].as_object()?;
    if is_single(properties) {
        let serving = properties["latestReadyRevisionName"].as_str().filter(|name| !name.is_empty())?;
        return Some(json!({"version": version_of(serving), "revision": serving}));
    }
    if mode(properties).eq_ignore_ascii_case("Multiple") {
        return configuration.contains_key("ingress").then(|| json!({"traffic": traffic(properties)}));
    }
    Some(json!({"mode": mode(properties)}))
}

/// The newest revision of an app in the single mode, while it does not serve yet.
#[must_use]
pub fn waiting(properties: &Value) -> Option<&str> {
    let newest = properties["latestRevisionName"].as_str().filter(|name| !name.is_empty())?;
    (is_single(properties) && properties["latestReadyRevisionName"] != newest).then_some(newest)
}

fn has_failed(revision: &Value) -> bool {
    let properties = &revision["properties"];
    properties["provisioningState"] == "Failed"
        || matches!(properties["runningState"].as_str(), Some("Failed" | "ActivationFailed"))
}

/// Whether a revision that does not serve yet will never do so. `age_s` counts from its creation.
#[must_use]
pub fn is_broken(revision: &Value, age_s: Option<i64>) -> bool {
    has_failed(revision) || age_s.is_some_and(|age| age > READY_WITHIN_S)
}

/// Whether the app can return to this revision. In the multiple mode the requests move at once, so the
/// revision has to run already.
#[must_use]
pub fn can_serve(properties: &Value, revision: &Value) -> bool {
    let of = &revision["properties"];
    if is_single(properties) {
        return of["provisioningState"] != "Failed" && of["template"]["containers"].is_array();
    }
    !has_failed(revision) && of["active"] == true && of["healthState"] != "Unhealthy"
}

/// The value to reach, see [`crate::change::Change::goal`].
///
/// # Errors
/// Returns a stable code when the app cannot return to this revision.
pub fn goal(current: &Value, target: &str) -> Result<Option<Value>, &'static str> {
    if current["mode"].is_string() {
        return Err("the_revision_mode_is_not_supported");
    }
    let version = version_of(target);
    if let Some(traffic) = current["traffic"].as_array() {
        if traffic.iter().all(|entry| entry["weight"] == 0) {
            return Err("the_app_has_no_requests_to_move");
        }
        if traffic.iter().any(|entry| entry["revision"] == target && entry["weight"] == 100) {
            return Ok(None);
        }
        if current["target_ready"] != true {
            return Err("the_revision_does_not_run");
        }
        // A label is an address of its own, so it stays where it is.
        let mut next: Vec<Value> = traffic.iter().filter(|entry| entry["label"].is_string()).cloned().collect();
        next.iter_mut().for_each(|entry| entry["weight"] = json!(0));
        match next.iter_mut().find(|entry| entry["revision"] == target && entry["latest"] == false) {
            Some(entry) => entry["weight"] = json!(100),
            None => next.push(json!({"revision": target, "latest": false, "weight": 100, "label": null})),
        }
        next.sort_by_key(|entry| (entry["revision"].to_string(), entry["latest"] == true));
        return Ok(Some(json!({"traffic": next})));
    }
    if !current["version"].is_string() {
        return Err("the_app_shows_no_revision");
    }
    if current["version"] == version.as_str() {
        return Ok(None);
    }
    if is_own_failure(current, target) {
        return Err("the_revision_did_not_start");
    }
    if current["target_ready"] != true {
        return Err("the_revision_is_gone_or_never_worked");
    }
    Ok(Some(json!({"version": version})))
}

#[must_use]
pub fn restored(before: &Value) -> Value {
    if before["traffic"].is_array() {
        json!({"traffic": before["traffic"]})
    } else {
        // A copy that does not start must not stay as the newest settings, although it never served.
        json!({"version": before["version"], "broken": null})
    }
}

/// The value as a person reads it. A goal holds only the version, and the request names its revision.
#[must_use]
pub fn in_words(value: &Value, target: &str) -> String {
    if let Some(traffic) = value["traffic"].as_array() {
        let parts = traffic.iter().filter(|one| one["weight"] != 0);
        let parts = parts.map(|one| format!("{} {}%", one["revision"].as_str().unwrap_or("?"), one["weight"]));
        return parts.collect::<Vec<_>>().join(", ");
    }
    let name = value["revision"].as_str().unwrap_or("");
    match (name, value["version"] == version_of(target).as_str()) {
        ("", true) => format!("the settings of {target}"),
        ("", false) => String::from("the earlier revision"),
        (copy, true) if copy != target => format!("{copy}, with the settings of {target}"),
        _ => name.to_string(),
    }
}

/// Whether the copy that FDAI made of the target does not start.
#[must_use]
pub fn is_own_failure(current: &Value, target: &str) -> bool {
    current["broken"].as_str().and_then(copied).is_some_and(|version| version == version_of(target))
}

/// The entries that Azure takes for `traffic` of a value.
#[must_use]
pub fn traffic_to_send(value: &Value) -> Value {
    let entry = |entry: &Value| {
        let mut sent = json!({"weight": entry["weight"]});
        if entry["latest"] == true {
            sent["latestRevision"] = json!(true);
        } else {
            sent["revisionName"] = entry["revision"].clone();
        }
        if entry["label"].is_string() {
            sent["label"] = entry["label"].clone();
        }
        sent
    };
    value["traffic"].as_array().into_iter().flatten().map(entry).collect()
}

/// The revision whose settings bring `version` back: the newest one that worked.
#[must_use]
pub fn source<'a>(revisions: &'a [Value], version: &str) -> Option<&'a Value> {
    let named = |one: &&Value| one["name"].as_str().is_some_and(|name| version_of(name) == version);
    let usable = |one: &&Value| !has_failed(one) && one["properties"]["template"]["containers"].is_array();
    let made = |one: &&Value| one["properties"]["createdTime"].as_str().unwrap_or("").to_string();
    revisions.iter().filter(named).filter(usable).max_by_key(made)
}

/// A request that keeps every field it does not name, so a field that only the newer settings have is
/// removed by name.
pub(crate) fn replacing(old: &Value, new: &Value) -> Value {
    let (Some(old), Some(new)) = (old.as_object(), new.as_object()) else {
        return new.clone();
    };
    let gone = old.keys().filter(|name| !new.contains_key(*name)).map(|name| (name.clone(), Value::Null));
    let kept = new.iter().map(|(name, value)| (name.clone(), replacing(old.get(name).unwrap_or(&Value::Null), value)));
    gone.chain(kept).collect::<Map<_, _>>().into()
}

/// The settings of an earlier revision, as a change of what the app has now.
#[must_use]
pub fn template_to_send(app: &Value, earlier: &Value, suffix: &str) -> Value {
    let mut template = replacing(&app["properties"]["template"], &earlier["properties"]["template"]);
    template["revisionSuffix"] = json!(suffix);
    template
}

/// The revisions that a person can choose from, the newest first, and which of them serve now. The
/// settings can hold secrets in plain text, so only the images of them are told.
#[must_use]
pub fn overview(app: &Value, revisions: &[Value]) -> Value {
    let properties = &app["properties"];
    let now = state(properties).unwrap_or(Value::Null);
    let share = |name: &str| match now["traffic"].as_array() {
        Some(all) => all.iter().filter(|one| one["revision"] == name).filter_map(|one| one["weight"].as_i64()).sum(),
        None => if now["revision"] == name { 100 } else { 0 },
    };
    let mut known: Vec<&Value> = revisions.iter().filter(|one| one["name"].is_string()).collect();
    known.sort_by_key(|one| std::cmp::Reverse(one["properties"]["createdTime"].as_str().unwrap_or("").to_string()));
    let list: Vec<Value> = known
        .iter()
        .map(|one| {
            let name = one["name"].as_str().unwrap_or("");
            let containers = one["properties"]["template"]["containers"].as_array();
            let images: Vec<&Value> = containers.into_iter().flatten().map(|container| &container["image"]).collect();
            let fits = now["mode"].is_null() && !now.is_null() && can_serve(properties, one)
                && share(name) < 100 && now["version"] != version_of(name).as_str();
            json!({"name": name, "created": one["properties"]["createdTime"], "images": images,
                "share": share(name), "fits": fits})
        })
        .collect();
    let serving = list.iter().position(|one| one["share"].as_i64() > Some(0));
    // The one before what serves now. A newer one that never served is no way back.
    let previous = serving.and_then(|at| list[at + 1..].iter().find(|one| one["fits"] == true));
    json!({
        "mode": mode(properties), "waiting": waiting(properties),
        "previous": previous.map(|one| one["name"].clone()), "revisions": list,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn revision(name: &str, day: u32, more: Value) -> Value {
        let mut one = json!({"name": name, "properties": {
            "createdTime": format!("2026-12-{day:02}T00:00:00+00:00"), "active": true, "provisioningState": "Provisioned",
            "template": {"containers": [{"name": "web", "image": format!("example.azurecr.io/web:{day}"), "env": [{"name": "KEY", "value": "secret-text"}]}]},
        }});
        for (name, value) in more.as_object().cloned().unwrap_or_default() {
            one["properties"][name] = value;
        }
        one
    }

    fn single(newest: &str, ready: &str) -> Value {
        json!({"configuration": {"activeRevisionsMode": "Single"}, "latestRevisionName": newest, "latestReadyRevisionName": ready})
    }

    fn several(traffic: Value) -> Value {
        json!({"configuration": {"activeRevisionsMode": "Multiple", "ingress": {"traffic": traffic}}, "latestRevisionName": "web--c"})
    }

    #[test]
    fn a_copy_runs_the_same_version_as_its_origin_and_fits_the_limit_of_azure() {
        let version = version_of("web--0000012");
        let copy = format!("web--{}", copy_suffix(&version, 1_798_600_000));
        assert_eq!(version_of(&copy), version);
        assert_ne!(version_of("web--0000013"), version);
        // The longest name of an app has 32 characters, and a name of a revision at most 54.
        assert!(32 + 2 + copy_suffix(&version, 1_798_600_000).len() <= 54, "{copy}");
        assert!(copied("web--fdai-test").is_none() && copied("web--fdai-1234-abc").is_none());
        let app = "scope-1/resource-group/rg/providers/microsoft.app/containerapps/web";
        assert!(is_of(app, &copy) && is_of(app, "web--0000012"));
        for other in ["api--1", "web", "web--", "web--1/../x", "web--A", "web--a?b"] {
            assert!(!is_of(app, other), "{other}");
        }
    }

    #[test]
    fn the_single_mode_returns_with_a_copy() {
        let mut now = state(&single("web--b", "web--b")).expect("state");
        assert_eq!(goal(&now, "web--a"), Err("the_revision_is_gone_or_never_worked"));
        now["target_ready"] = json!(true);
        let wanted = goal(&now, "web--a").expect("goal").expect("change");
        let copy = format!("web--{}", copy_suffix(&version_of("web--a"), 9));
        let after = state(&single(&copy, &copy)).expect("state");
        assert!(crate::change::Change::shows(&after, &wanted) && goal(&after, "web--a") == Ok(None));
        assert!(!crate::change::Change::shows(&after, &restored(&now)));
        assert!(crate::change::Change::shows(&now, &restored(&now)));
        assert_eq!(in_words(&now, "web--a"), "web--b");
        assert_eq!(in_words(&wanted, "web--a"), "the settings of web--a");
        assert_eq!(in_words(&after, "web--a"), format!("{copy}, with the settings of web--a"));
        // The copy does not start, so the one before keeps serving.
        let stuck = single(&copy, "web--b");
        assert_eq!(waiting(&stuck), Some(copy.as_str()));
        now["broken"] = json!(copy);
        assert!(is_own_failure(&now, "web--a") && !is_own_failure(&now, "web--c"));
        assert_eq!(goal(&now, "web--a"), Err("the_revision_did_not_start"));
        now["broken"] = json!("web--new");
        assert!(!is_own_failure(&now, "web--new"), "a failed deployment of somebody else is not ours");
        assert_eq!(state(&json!({"configuration": {}})), None);
    }

    #[test]
    fn the_multiple_mode_moves_the_requests_and_keeps_the_labels() {
        let mut now = state(&several(json!([
            {"latestRevision": true, "weight": 80}, {"revisionName": "web--b", "weight": 20, "label": "blue"},
            {"revisionName": "web--old", "weight": 0},
        ]))).expect("state");
        assert_eq!(now["traffic"].as_array().map(Vec::len), Some(2));
        assert_eq!(goal(&now, "web--a"), Err("the_revision_does_not_run"));
        now["target_ready"] = json!(true);
        let wanted = goal(&now, "web--a").expect("goal").expect("change");
        assert_eq!(in_words(&now, "web--a"), "web--b 20%, web--c 80%");
        assert_eq!(traffic_to_send(&wanted), json!([
            {"weight": 100, "revisionName": "web--a"}, {"weight": 0, "revisionName": "web--b", "label": "blue"},
        ]));
        let labelled = goal(&now, "web--b").expect("goal").expect("change");
        assert_eq!(traffic_to_send(&labelled), json!([{"weight": 100, "revisionName": "web--b", "label": "blue"}]));
        assert_eq!(traffic_to_send(&restored(&now)), json!([
            {"weight": 20, "revisionName": "web--b", "label": "blue"}, {"weight": 80, "latestRevision": true},
        ]));
        assert_eq!(goal(&state(&several(json!([]))).expect("state"), "web--a"), Err("the_app_has_no_requests_to_move"));
        let latest = state(&several(json!([{"latestRevision": true, "weight": 100}]))).expect("state");
        assert_eq!(goal(&latest, "web--c"), Ok(None));
        let labels = json!({"configuration": {"activeRevisionsMode": "Labels"}});
        assert_eq!(goal(&state(&labels).expect("state"), "web--a"), Err("the_revision_mode_is_not_supported"));
    }

    #[test]
    fn the_earlier_settings_replace_the_newer_ones_completely() {
        let app = json!({"properties": {"template": {"containers": [{"image": "b"}], "volumes": [], "terminationGracePeriodSeconds": 5,
            "scale": {"minReplicas": 2, "rules": [{"name": "http"}]}}}});
        let earlier = json!({"properties": {"template": {"containers": [{"image": "a"}], "revisionSuffix": "old", "scale": {"minReplicas": 1}}}});
        assert_eq!(template_to_send(&app, &earlier, "fdai-x-1"), json!({
            "containers": [{"image": "a"}], "volumes": null, "terminationGracePeriodSeconds": null,
            "scale": {"minReplicas": 1, "rules": null}, "revisionSuffix": "fdai-x-1",
        }));
        let version = version_of("web--a");
        let copy = format!("web--{}", copy_suffix(&version, 5));
        let all = [revision("web--a", 1, json!({})), revision(&copy, 3, json!({"provisioningState": "Failed"})), revision("web--b", 2, json!({}))];
        assert_eq!(source(&all, &version).map(|one| &one["name"]), Some(&json!("web--a")));
    }

    #[test]
    fn a_person_chooses_from_what_worked_and_never_sees_the_settings() {
        let revisions = [
            revision("web--a", 1, json!({"active": false})), revision("web--b", 2, json!({"provisioningState": "Failed"})),
            revision("web--c", 3, json!({})), revision("web--d", 4, json!({"runningState": "Failed"})),
        ];
        let seen = overview(&json!({"properties": single("web--d", "web--c")}), &revisions);
        assert_eq!((&seen["previous"], &seen["waiting"]), (&json!("web--a"), &json!("web--d")));
        assert_eq!(seen["revisions"][3]["images"], json!(["example.azurecr.io/web:1"]));
        assert!(!seen.to_string().contains("secret-text"));
        // In the multiple mode an inactive one has to be started first.
        let app = json!({"properties": several(json!([{"revisionName": "web--c", "weight": 100}]))});
        assert_eq!(overview(&app, &revisions)["previous"], Value::Null);
        assert!(is_broken(&revisions[3], None) && is_broken(&revisions[2], Some(300)) && !is_broken(&revisions[2], Some(20)));
    }
}
