// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which images a scan could not compare with a list of known vulnerabilities, wholly or in part.
//!
//! An image without a finding looks safe. That is only true for the kinds of packages that a list covers, so
//! every screen that shows the result of an image also needs to know what was left open.

use super::*;

const LIST_MISSING: &str = "image.osv_ecosystem_missing.";
const RELEASE_MISSING: &str = "image.osv_release_missing";
const PACKAGES_UNREAD: &str = "image.os_packages_unread";
/// No list at all, or one that could not be read.
const NO_LIST: [&str; 2] = ["image.osv_db_missing", "image.osv_db_load_failed"];

fn code_of(limit: &Value) -> &str {
    limit.pointer("/descriptor/id").and_then(Value::as_str).unwrap_or("")
}

/// `Azure Linux`, `azure_linux` and `azurelinux` are the same kind.
fn plain(kind: &str) -> String {
    kind.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

fn missing_kinds(limits: &[Value]) -> Vec<String> {
    limits.iter().filter_map(|limit| code_of(limit).strip_prefix(LIST_MISSING)).map(plain).collect()
}

/// Whether the scan had a list for this package. An empty result means something only then.
pub(super) fn was_compared(component: &Value, limits: &[Value]) -> bool {
    if limits.iter().any(|limit| NO_LIST.contains(&code_of(limit))) {
        return false;
    }
    let missing = missing_kinds(limits);
    let os_release_missing = limits.iter().any(|limit| code_of(limit) == RELEASE_MISSING);
    let text = |key: &str| component.get(key).and_then(Value::as_str).unwrap_or("");
    // `pkg:deb/ubuntu/curl@8.5` names the kind twice, and the distribution only in the second part.
    let purl = text("purl").strip_prefix("pkg:").unwrap_or("");
    if os_release_missing && ["deb/", "rpm/", "apk/"].iter().any(|kind| purl.starts_with(kind)) {
        return false;
    }
    let mut names = vec![plain(text("ecosystem"))];
    names.extend(purl.split('/').take(2).map(plain));
    !missing.iter().any(|kind| names.contains(kind))
}

/// What one scan left open: `[{reason, kinds}]`. `available_now` says that the list has arrived since then, so
/// a new check closes the gap.
pub(super) fn gaps(receipt: &Value, lists_now: &[String]) -> Vec<Value> {
    let limits = receipt["analyzer_coverage_limits"].as_array().map_or(&[][..], Vec::as_slice);
    let has = |code: &str| limits.iter().any(|limit| code_of(limit) == code);
    if NO_LIST.iter().any(|code| has(code)) || receipt.pointer("/osv_db/total_advisories").and_then(Value::as_u64) == Some(0) {
        return vec![json!({ "reason": "no_list", "kinds": [], "available_now": !lists_now.is_empty() })];
    }
    let mut found = Vec::new();
    let missing: BTreeSet<String> = limits
        .iter()
        .filter_map(|limit| code_of(limit).strip_prefix(LIST_MISSING))
        .map(|kind| kind.replace('_', " "))
        .collect();
    if !missing.is_empty() {
        let available_now = missing.iter().all(|kind| lists_now.iter().any(|list| plain(list) == plain(kind)));
        found.push(json!({ "reason": "list_missing", "kinds": missing, "available_now": available_now }));
    }
    if has(RELEASE_MISSING) {
        let releases: BTreeSet<&str> = limits
            .iter()
            .filter(|limit| code_of(limit) == RELEASE_MISSING)
            .filter_map(|limit| limit.pointer("/message/text")?.as_str()?.rsplit_once(" for ").map(|(_, release)| release))
            .collect();
        found.push(json!({ "reason": "release_missing", "kinds": releases, "available_now": false }));
    }
    if has(PACKAGES_UNREAD) {
        found.push(json!({ "reason": "packages_unread", "kinds": [], "available_now": false }));
    }
    found
}

/// The images whose newest scan left something open. `scan_runs` starts with the newest one.
pub(super) fn unchecked_images(scan_runs: &[Value], lists: &Value) -> Vec<Value> {
    let lists_now: Vec<String> =
        lists["ecosystems"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    let mut seen = BTreeSet::new();
    scan_runs
        .iter()
        .filter_map(|run| {
            let target = run.pointer("/coverage_receipt/image_target")?.as_str().filter(|image| !image.is_empty() && !image.starts_with("resource://"))?;
            if !seen.insert((run["repo_id"].to_string(), target)) {
                return None;
            }
            let gaps = gaps(&run["coverage_receipt"], &lists_now);
            (!gaps.is_empty()).then(|| {
                json!({
                    "image": target.strip_prefix("registry://").unwrap_or(target), "image_target": target,
                    "repo": run["repo_id"], "observed_at": run["started_at"], "gaps": gaps,
                })
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(id: &str, text: &str) -> Value {
        json!({ "descriptor": { "id": id }, "message": { "text": text } })
    }
    fn run(image: &str, at: &str, limits: Value) -> Value {
        json!({ "repo_id": "container-image", "started_at": at, "coverage_receipt": {
            "image_target": image, "analyzer_coverage_limits": limits, "osv_db": { "total_advisories": 9 } } })
    }

    #[test]
    fn an_image_without_a_list_for_its_packages_is_named_with_the_reason() {
        let ubuntu = json!([limit("image.osv_ecosystem_missing.ubuntu", "")]);
        let runs = [
            run("registry://reg.example/app:1", "2026-12-30T02:00:00Z", ubuntu.clone()),
            run("registry://reg.example/web:1", "2026-12-30T01:00:00Z", json!([])),
            // Only the newest scan counts, in both directions.
            run("registry://reg.example/app:1", "2026-12-29T02:00:00Z", json!([])),
            run("registry://reg.example/web:1", "2026-12-29T01:00:00Z", ubuntu),
            json!({ "repo_id": "shop", "coverage_receipt": {} }),
        ];
        let open = unchecked_images(&runs, &json!({ "ecosystems": ["Debian"] }));
        assert_eq!(open.len(), 1, "{open:?}");
        assert_eq!(open[0]["image"], json!("reg.example/app:1"));
        assert_eq!(open[0]["gaps"], json!([{ "reason": "list_missing", "kinds": ["ubuntu"], "available_now": false }]));
        let later = unchecked_images(&runs, &json!({ "ecosystems": ["Debian", "Ubuntu"] }));
        assert_eq!(later[0]["gaps"][0]["available_now"], json!(true), "a new check is enough");
    }

    #[test]
    fn a_missing_release_unread_packages_and_no_list_have_their_own_reason() {
        let limits = json!([
            limit("image.osv_release_missing", "the vulnerability list has no entries for Ubuntu 25.10"),
            limit("image.os_packages_unread", "")
        ]);
        let open = unchecked_images(&[run("a", "", limits)], &json!({}));
        assert_eq!(open[0]["gaps"][0], json!({ "reason": "release_missing", "kinds": ["Ubuntu 25.10"], "available_now": false }));
        assert_eq!(open[0]["gaps"][1]["reason"], json!("packages_unread"));
        let open = unchecked_images(&[run("a", "", json!([limit("image.osv_db_missing", "")]))], &json!({}));
        assert_eq!(open[0]["gaps"], json!([{ "reason": "no_list", "kinds": [], "available_now": false }]));
        assert!(unchecked_images(&[run("a", "", json!([limit("image.platforms_left_out", "")]))], &json!({})).is_empty());
    }

    #[test]
    fn a_package_is_only_free_of_problems_when_a_list_covers_it() {
        let ubuntu = json!({ "purl": "pkg:deb/ubuntu/curl@8.5", "ecosystem": "deb" });
        let azure = json!({ "purl": "pkg:rpm/azurelinux/curl@8.5", "ecosystem": "Azure Linux" });
        let pip = json!({ "purl": "pkg:pypi/pip@24", "ecosystem": "Python" });
        let missing = |kind: &str| [limit(&format!("image.osv_ecosystem_missing.{kind}"), "")];
        assert!(!was_compared(&ubuntu, &missing("ubuntu")) && was_compared(&pip, &missing("ubuntu")));
        assert!(!was_compared(&azure, &missing("azure_linux")) && was_compared(&ubuntu, &missing("azure_linux")));
        let release = [limit("image.osv_release_missing", "")];
        assert!(!was_compared(&ubuntu, &release) && was_compared(&pip, &release));
        assert!(!was_compared(&pip, &[limit("image.osv_db_missing", "")]) && was_compared(&pip, &[]));
    }
}
