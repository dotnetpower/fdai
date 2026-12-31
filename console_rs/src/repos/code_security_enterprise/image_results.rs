// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Chooses the results of an image scan that the Console keeps.

use super::*;

/// The analyzer reports a problem once for each platform of an image. Keeps one of them, puts the worst
/// problems first, and keeps at most `limit`. Returns how many different problems it left out.
pub(super) fn keep_worst_once(sarif: &mut Value, limit: usize) -> usize {
    let Some(results) = sarif.pointer_mut("/runs/0/results").and_then(Value::as_array_mut) else {
        return 0;
    };
    results.sort_by_cached_key(urgency);
    let mut seen = BTreeSet::new();
    results.retain(|result| seen.insert(problem(result)));
    let left_out = results.len().saturating_sub(limit);
    if left_out > 0 {
        // One old kernel or Windows has thousands of problems and one update. It must not hide an application.
        let mut of_package: HashMap<String, usize> = HashMap::new();
        let place: Vec<bool> = results.iter().map(|result| {
            let count = of_package.entry(result["properties"]["packageName"].as_str().unwrap_or("").to_owned()).or_default();
            *count += 1;
            *count > limit / 4
        }).collect();
        let mut place = place.into_iter();
        let (first, later): (Vec<Value>, Vec<Value>) = std::mem::take(results).into_iter().partition(|_| !place.next().unwrap_or(false));
        *results = first.into_iter().chain(later).collect();
    }
    results.truncate(limit);
    results.sort_by_cached_key(urgency);
    left_out
}

/// Makes the image a part of the identity of an issue. The scanner names an issue after its package,
/// version and CVE, so all images with the same base would share one issue: the others would look safe,
/// and a decision about one would count for all. Runs that were stored before this are read the same way.
pub(crate) fn own_identity(issue: &mut Value) {
    let Some(map) = issue.as_object_mut() else { return };
    let text = |name: &str| map.get(name).and_then(Value::as_str).unwrap_or("").to_string();
    let (image, id) = (text("image_target"), text("issue_id"));
    if image.is_empty() || id.is_empty() || map.get("identity").is_some_and(|kind| kind == "image") {
        return;
    }
    let fingerprint = deterministic_hex_digest(&[&id, &text("fingerprint"), &image]);
    let kind = id.rsplit_once('-').map_or("CS-SCA", |(kind, _)| kind);
    let own = format!("{kind}-{}", short_digest_id(&fingerprint));
    map.insert(String::from("issue_id"), json!(own));
    map.insert(String::from("earlier_issue_id"), json!(id));
    map.insert(String::from("fingerprint"), json!(fingerprint));
    map.insert(String::from("identity"), json!("image"));
}

/// A lower value is more urgent.
fn urgency(result: &Value) -> (bool, u8, bool, i64) {
    let level = match result["level"].as_str() {
        Some("error") => 0,
        Some("warning") => 1,
        _ => 2,
    };
    let properties = &result["properties"];
    let score = properties["cvssScore"].as_f64().unwrap_or(0.0);
    (
        properties["kevExploited"] != true,
        level,
        properties["imageReachability"] != "entrypoint_reachable",
        -(score * 10.0).round() as i64,
    )
}

fn problem(result: &Value) -> [String; 3] {
    let text = |path: &str| result.pointer(path).and_then(Value::as_str).unwrap_or("").to_owned();
    [
        text("/ruleId"),
        text("/locations/0/physicalLocation/artifactLocation/uri"),
        text("/properties/packageName"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cve(id: &str, package: &str, level: &str, reach: &str) -> Value {
        json!({
            "ruleId": id, "level": level, "message": {"text": id},
            "locations": [{"physicalLocation": {"artifactLocation": {"uri": format!("image/{package}")}}}],
            "properties": {
                "packageName": package, "imageReachability": reach, "weaknessClass": "vulnerable_dependency",
            },
        })
    }

    #[test]
    fn the_same_package_in_two_images_is_two_issues() {
        let found = |image: &str| {
            json!({
                "issue_id": "CS-SCA-0123456789", "fingerprint": "sha256:0123456789", "repo": "container-image",
                "file_path": "image/openssl", "start_line": 1, "weakness_class": "vulnerable_dependency",
                "advisory_ids": ["CVE-2026-1"], "package_name": "openssl", "image_target": image,
            })
        };
        let run = |image: &str, issue: Value| {
            let mut row = vec![Some(String::new()); 17];
            row[1] = Some(String::from("container-image"));
            row[8] = Some(json!({ "image_target": image }).to_string());
            row[13] = Some(json!([issue]).to_string());
            row
        };
        // The second run was stored with its own identity already, the first one before that.
        let mut second = found("registry://reg.example/b:1");
        own_identity(&mut second);
        let once = second.clone();
        own_identity(&mut second);
        assert_eq!(second, once, "a second reading changes nothing");
        let runs = [
            run("registry://reg.example/a:1", found("registry://reg.example/a:1")),
            run("registry://reg.example/b:1", second),
        ];
        let mut issues = Vec::new();
        merge_latest_scan_run_issues(&mut issues, &runs, &[]);
        let images: Vec<_> = issues.iter().filter_map(|i| i["image_target"].as_str()).collect();
        assert_eq!(images, ["registry://reg.example/a:1", "registry://reg.example/b:1"]);
        assert_ne!(issues[0]["issue_id"], issues[1]["issue_id"]);
        assert!(issues.iter().all(|i| i["issue_id"].as_str().is_some_and(|id| id.starts_with("CS-SCA-"))));

        let mut code = json!({ "issue_id": "CS-SAST-1", "fingerprint": "f" });
        own_identity(&mut code);
        assert_eq!(code["issue_id"], "CS-SAST-1", "an issue in code keeps its identity");
    }

    #[test]
    fn a_problem_of_three_platforms_is_one_issue_and_the_worst_come_first() {
        let used = "entrypoint_reachable";
        let mut results = vec![cve("CVE-2026-3", "zlib", "note", "installed_unused")];
        for _platform in ["linux/amd64", "linux/arm64", "linux/arm"] {
            results.push(cve("CVE-2026-1", "glibc", "error", "installed_unused"));
            results.push(cve("CVE-2026-2", "glibc", "error", used));
        }
        let mut sarif = json!({"version": "2.1.0", "runs": [{"results": results}]});
        assert_eq!(keep_worst_once(&mut sarif, 2), 1, "the note is left out");

        let kept = parse_sarif_2_1_0(&sarif.to_string(), "container-image", "abc", 10);
        let kept = kept.map(|s| s.findings).unwrap_or_default();
        let ids: Vec<_> = kept.iter().map(|f| f.rule_id.as_str()).collect();
        assert_eq!(ids, ["CVE-2026-2", "CVE-2026-1"]);
        assert!(kept.iter().all(|f| f.category == "sca" && f.advisory_ids == [f.rule_id.clone()]));
    }
}
