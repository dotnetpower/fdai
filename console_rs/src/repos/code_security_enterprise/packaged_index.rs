// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Uses the package vulnerability index of a vulnerability data package.
//!
//! The index is one folder whose files belong together, so it is exchanged as a whole and never mixed.

use super::*;

/// Names the package that an index came from. It has no `.json` ending, because the analyzer reads those.
const PACKAGE_NOTE: &str = "fdai-package-version";
const KEV_CATALOG: &str = "kev-catalog.json";

#[derive(Debug, PartialEq, Eq)]
pub enum IndexChoice {
    Used,
    /// The index here is at least as new.
    KeptNewer,
    /// The index here is recent and has lists that the package leaves out.
    KeptWider(Vec<String>),
}

pub(super) fn package_of(dir: &Path) -> Option<String> {
    let version = std::fs::read_to_string(dir.join(PACKAGE_NOTE)).ok()?;
    let version = version.trim();
    (!version.is_empty() && version.len() <= 20 && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')).then(|| version.to_owned())
}

/// Where the index is, or where the analyzer would create it.
#[must_use]
pub fn index_folder() -> Option<PathBuf> {
    if let Some(found) = resolve_offline_osv_db_dir() {
        return Some(found);
    }
    let set = |name: &str| std::env::var(name).ok().filter(|value| !value.trim().is_empty()).map(PathBuf::from);
    set("FDAI_OSV_DB_DIR").or_else(|| {
        let cache = set("XDG_CACHE_HOME").or_else(|| set("HOME").map(|home| home.join(".cache")))?;
        Some(cache.join("fdai-code-security").join("osv-db"))
    })
}

fn read_meta(dir: &Path) -> Value {
    std::fs::read(dir.join("osv-index-meta.json")).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or(Value::Null)
}

fn names(meta: &Value) -> Vec<String> {
    meta["ecosystems"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}

fn choose(own: &Value, packaged: &Value, now_s: i64) -> IndexChoice {
    let built = |meta: &Value| meta["built_at_unix_s"].as_i64().unwrap_or(0);
    if own["total_advisories"].as_u64().unwrap_or(0) == 0 {
        return IndexChoice::Used;
    }
    if built(own) >= built(packaged) {
        return IndexChoice::KeptNewer;
    }
    let offered = names(packaged);
    let only_here: Vec<String> = names(own).into_iter().filter(|name| !offered.contains(name)).collect();
    // After two weeks an index counts as out of date. Then the fresh lists are worth more than the extra one.
    if only_here.is_empty() || now_s - built(own) > 14 * 86_400 {
        IndexChoice::Used
    } else {
        IndexChoice::KeptWider(only_here)
    }
}

/// Exchanges the index for the checked one in `packaged`, which must be on the same disk. An earlier index
/// stays in place when anything goes wrong.
pub async fn use_packaged_index(packaged: &Path, kev: &str, version: &str) -> Result<IndexChoice, String> {
    let _permit = osv_refresh_semaphore().acquire().await.map_err(|_| String::from("the list is not available"))?;
    let target = index_folder().ok_or_else(|| String::from("no folder for the list"))?;
    let choice = exchange(packaged, &target, kev, version, now_epoch_s())?;
    if choice == IndexChoice::Used {
        invalidate_scanner_inventory_cache();
    }
    Ok(choice)
}

fn exchange(packaged: &Path, target: &Path, kev: &str, version: &str, now_s: i64) -> Result<IndexChoice, String> {
    let to_text = |error: std::io::Error| format!("the list could not be stored: {error}");
    let offered = read_meta(packaged);
    if offered["total_advisories"].as_u64().unwrap_or(0) == 0 {
        return Err(String::from("the package has no list of packages"));
    }
    if package_of(target).as_deref() == Some(version) {
        return Ok(IndexChoice::Used); // Read before the service restarted.
    }
    let choice = choose(&read_meta(target), &offered, now_s);
    if choice != IndexChoice::Used {
        return Ok(choice);
    }
    std::fs::write(packaged.join(KEV_CATALOG), kev).map_err(to_text)?;
    std::fs::write(packaged.join(PACKAGE_NOTE), version).map_err(to_text)?;
    swap_in(packaged, target)?;
    Ok(choice)
}

/// Puts `fresh` in the place of `target`. Both are folders on the same disk.
pub(super) fn swap_in(fresh: &Path, target: &Path) -> Result<(), String> {
    let to_text = |error: std::io::Error| format!("the list could not be stored: {error}");
    let earlier = target.with_extension("earlier");
    if target.exists() {
        if earlier.exists() {
            std::fs::remove_dir_all(&earlier).map_err(to_text)?;
        }
        std::fs::rename(target, &earlier).map_err(to_text)?;
    }
    if let Err(error) = std::fs::rename(fresh, target) {
        if earlier.exists() {
            std::fs::rename(&earlier, target).map_err(to_text)?;
        }
        return Err(to_text(error));
    }
    let _ = std::fs::remove_dir_all(&earlier);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn meta(built: i64, kinds: &[&str]) -> Value {
        json!({"schema_version": 2, "built_at_unix_s": built, "ecosystems": kinds, "total_advisories": 5})
    }

    fn folder(root: &Path, name: &str, meta: &Value) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).expect("folder");
        std::fs::write(dir.join("osv-index-meta.json"), meta.to_string()).expect("meta");
        dir
    }

    #[test]
    fn an_index_is_replaced_only_by_a_newer_one_that_loses_nothing_recent() {
        let packaged = meta(NOW, &["npm"]);
        assert_eq!(choose(&Value::Null, &packaged, NOW), IndexChoice::Used);
        assert_eq!(choose(&meta(NOW - 60, &["npm"]), &packaged, NOW), IndexChoice::Used);
        assert_eq!(choose(&meta(NOW, &["npm"]), &packaged, NOW), IndexChoice::KeptNewer);
        let wide = ["npm", "Ubuntu"];
        assert_eq!(choose(&meta(NOW - 60, &wide), &packaged, NOW), IndexChoice::KeptWider(vec!["Ubuntu".into()]));
        assert_eq!(choose(&meta(NOW - 15 * 86_400, &wide), &packaged, NOW), IndexChoice::Used);
    }

    #[test]
    fn a_failed_exchange_leaves_the_earlier_index_in_place() {
        let root = std::env::temp_dir().join(format!("fdai-packaged-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = folder(&root, "osv-db", &meta(1, &["npm"]));
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).expect("folder");
        assert!(exchange(&empty, &target, "{}", "2026.12.29", NOW).is_err());
        assert_eq!(read_meta(&target)["built_at_unix_s"], 1);

        let fresh = folder(&root, "fresh", &meta(NOW, &["npm"]));
        assert_eq!(exchange(&fresh, &target, "{}", "2026.12.29", NOW), Ok(IndexChoice::Used));
        assert_eq!(read_meta(&target)["built_at_unix_s"], NOW);
        assert_eq!(package_of(&target).as_deref(), Some("2026.12.29"));
        assert!(target.join(KEV_CATALOG).is_file() && !fresh.exists() && !target.with_extension("earlier").exists());
        let again = folder(&root, "again", &meta(NOW, &["npm"]));
        assert_eq!(exchange(&again, &target, "{}", "2026.12.29", NOW), Ok(IndexChoice::Used), "after a restart");
        std::fs::remove_dir_all(&root).expect("clean up");
    }

    #[test]
    fn one_missing_list_is_downloaded_with_the_usual_ones_after_a_package() {
        assert!(with_all_lists("Ubuntu").starts_with("crates.io,") && with_all_lists("Ubuntu").ends_with(",Ubuntu"));
        assert_eq!(with_all_lists("npm"), with_all_lists("PyPI"));
    }
}
