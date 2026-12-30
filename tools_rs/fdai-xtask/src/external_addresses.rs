// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps the list for the firewall request complete.
//!
//! A company opens its firewall before the installation, and each later opening can take days. Every
//! outside address in the product code therefore has to stand in `fdai_contracts::firewall_needs`:
//! as part of a feature, as required, or with the reason why nothing calls it. The same holds for
//! every setting whose value is an address.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use fdai_contracts::firewall_needs::{is_known_host, is_known_setting};
use fdai_contracts::runtime_settings::{catalog, SettingKind};

use crate::ops::list_git_tracked_files;

const LIST: &str = "crates/contracts/fdai-contracts/src/firewall_needs.rs";
const PRODUCT: [&str; 9] = [
    "console_rs/src/",
    "services_rs/",
    "crates/",
    "extensions_rs/",
    "lifecycle_rs/agent/",
    "lifecycle_rs/hub/src/",
    "lifecycle_rs/manager/",
    "lifecycle_rs/release-hub/src/",
    "scripts/deployment/azure/",
];

fn is_product_code(path: &str) -> bool {
    let test_part = |part: &str| {
        let name = part.trim_end_matches(".rs").trim_end_matches(".sh");
        matches!(name, "test" | "tests" | "benches" | "examples")
            || name.starts_with("tests_")
            || name.starts_with("test_")
            || name.starts_with("test-")
            || name.ends_with("_test")
            || name.ends_with("_tests")
            || name.ends_with("-test")
            || name.contains("_tests_")
    };
    path != LIST
        && (path.ends_with(".rs") || path.ends_with(".sh"))
        && PRODUCT.iter().any(|root| path.starts_with(root))
        && !path.split('/').any(test_part)
}

/// Lines before the unit tests of the file, without whole-line comments.
fn product_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut lines = text.lines().enumerate().peekable();
    std::iter::from_fn(move || loop {
        let (index, line) = lines.next()?;
        if line == "#[cfg(test)]" {
            // A test module ends the product code. A single test item does not.
            let mut ahead = lines.clone().map(|(_, l)| l).skip_while(|l| l.starts_with("#["));
            if ahead.next().is_some_and(|l| l.contains("mod ") && l.trim_end().ends_with('{')) {
                return None;
            }
        }
        let start = line.trim_start();
        if !start.starts_with("//") && !start.starts_with('#') {
            return Some((index + 1, line));
        }
    })
}

/// Host names of the literal addresses in one line. A part that the program fills in becomes `x`.
fn hosts(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    for scheme in ["https://", "wss://"] {
        for (at, _) in line.match_indices(scheme) {
            let rest = &line[at + scheme.len()..];
            let end = rest.find(|c: char| c.is_whitespace() || "/\"'\\)>`?,;".contains(c)).unwrap_or(rest.len());
            let mut token = &rest[..end];
            let filled = match (token.find('{'), token.rfind('}')) {
                (Some(open), _) if token[..open].contains('.') && !token[..open].ends_with(['.', '-']) => {
                    token = &token[..open];
                    false
                }
                (Some(_), Some(close)) => {
                    token = &token[close + 1..];
                    true
                }
                (Some(_), None) => continue,
                // `${NAME:-https://host}`: the brace closes the variable, not the address.
                (None, Some(close)) => {
                    token = &token[..close];
                    false
                }
                (None, None) => false,
            };
            let token = token.rsplit('@').next().unwrap_or(token).split([':', '|', '#', '$']).next().unwrap_or("");
            let token = token.trim_start_matches('*').trim_end_matches('.').to_ascii_lowercase();
            let host = if filled || token.starts_with('.') { format!("x{token}") } else { token };
            let named = host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
            let ending = host.rsplit_once('.').map_or("", |(_, last)| last);
            if named && ending.len() >= 2 && ending.chars().all(|c| c.is_ascii_alphabetic()) {
                found.push(host);
            }
        }
    }
    found
}

/// Names that can never belong to a real service.
fn is_example(host: &str) -> bool {
    let label = |name: &str| host.split('.').any(|part| part == name);
    ["test", "invalid", "local", "localhost", "example", "internal", "blocked"].iter().any(|name| label(name))
}

/// Fails when product code or a setting names an outside address that no list explains.
///
/// # Errors
///
/// Returns the unknown addresses with their places, or a reason why the files could not be read.
pub fn check_external_addresses(root: &Path) -> Result<usize, String> {
    let mut unknown: BTreeMap<String, String> = BTreeMap::new();
    let mut checked = 0;
    for path in list_git_tracked_files(root)?.into_iter().filter(|path| is_product_code(path)) {
        let Ok(text) = fs::read_to_string(root.join(&path)) else { continue };
        for (line, code) in product_lines(&text) {
            for host in hosts(code) {
                checked += 1;
                if !is_example(&host) && !is_known_host(&host) {
                    unknown.entry(host).or_insert_with(|| format!("{path}:{line}"));
                }
            }
        }
    }
    if checked == 0 {
        return Err(String::from("no address was found in the product code, so the check itself is broken"));
    }
    for spec in &catalog().variables {
        let address = matches!(
            spec.kind,
            SettingKind::HttpsUrl | SettingKind::HttpsUrlList | SettingKind::SecretUrl | SettingKind::Host | SettingKind::HostList
        );
        if address && !is_known_setting(&spec.name) {
            unknown.insert(spec.name.clone(), String::from("config/runtime-settings-catalog.json"));
        }
    }
    if unknown.is_empty() {
        return Ok(checked);
    }
    let list: Vec<String> = unknown.iter().map(|(host, place)| format!("{host} ({place})")).collect();
    Err(format!(
        "{} outside addresses are missing on the list for the firewall request:\n  {}\nAdd each one to {LIST}: \
         to the feature that uses it, to the required hosts, or to NOT_CALLED or SETTINGS_WITHOUT_ADDRESS with \
         the reason.",
        list.len(),
        list.join("\n  ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_read_from_code_and_scripts() {
        for (line, expected) in [
            (r#"let u = "https://api.new-service.com/v1";"#, vec!["api.new-service.com"]),
            (r#"format!("https://{account}.blob.core.windows.net/{c}")"#, vec!["x.blob.core.windows.net"]),
            (r#"format!("https://prod-{n}.logic.azure.com")"#, vec!["x.logic.azure.com"]),
            (r#"format!("https://slack.com{path}")"#, vec!["slack.com"]),
            (r#"X="${FDAI_ARM:-https://management.azure.com}""#, vec!["management.azure.com"]),
            (r#""wss://live.new-service.com:443/a https://b.org""#, vec!["b.org", "live.new-service.com"]),
            (r#""https://*.scm.azurewebsites.net""#, vec!["x.scm.azurewebsites.net"]),
            (r#"format!("https://{host}/")"#, vec![]),
            (r#""https://" "https://127.0.0.1:8021/""#, vec![]),
        ] {
            assert_eq!(hosts(line), expected, "{line}");
        }
    }

    #[test]
    fn comments_and_unit_tests_do_not_count() {
        let text = "// https://a.org\nlet a = 1;\n#[cfg(test)]\nfn helper() {}\nlet b = 2;\n#[cfg(test)]\n#[allow(x)]\nmod tests {\nlet c = 3;";
        let kept: Vec<usize> = product_lines(text).map(|(line, _)| line).collect();
        assert_eq!(kept, [2, 4, 5]);
        assert!(is_product_code("console_rs/src/telegram.rs"));
        for path in ["console_rs/src/telegram_tests.rs", "crates/a/tests/b.rs", "docs/a.md", LIST] {
            assert!(!is_product_code(path), "{path}");
        }
    }

    #[test]
    fn a_new_service_is_not_known() {
        assert!(!is_example("api.new-service.com") && !is_known_host("api.new-service.com"));
        assert!(is_example("console.example.com") && is_example("a.invalid"));
    }
}
