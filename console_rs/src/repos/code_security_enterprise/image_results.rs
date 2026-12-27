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
    results.truncate(limit);
    left_out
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
