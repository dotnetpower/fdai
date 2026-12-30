// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust template fragment loader with compile-time embedding and optional
//! local development hot-reload (`FDAI_CONSOLE_DEV_RELOAD=1`).
//!
//! Production/release builds always serve compile-time assembled `&'static str`
//! blobs (zero disk I/O, single-binary deployment). When `FDAI_CONSOLE_DEV_RELOAD=1`
//! is explicitly enabled in local development, HTML/CSS/JS fragments under
//! `console_rs/templates/` and `console_rs/assets/` are assembled directly from
//! disk on each request so edits appear on browser refresh (`F5`) without waiting
//! for `cargo build`.

use std::borrow::Cow;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const MAX_INCLUDE_DEPTH: usize = 8;

pub const EMBEDDED_OVERVIEW: &str =
    include_str!(concat!(env!("OUT_DIR"), "/assembled_overview.html"));
pub const EMBEDDED_OPERATIONS: &str =
    include_str!(concat!(env!("OUT_DIR"), "/assembled_operations.html"));
pub const EMBEDDED_AGENTS: &str = include_str!(concat!(env!("OUT_DIR"), "/assembled_agents.html"));
pub const EMBEDDED_GOVERNANCE: &str =
    include_str!(concat!(env!("OUT_DIR"), "/assembled_governance.html"));
pub const EMBEDDED_EVIDENCE: &str =
    include_str!(concat!(env!("OUT_DIR"), "/assembled_evidence.html"));
pub const EMBEDDED_SETTINGS: &str =
    include_str!(concat!(env!("OUT_DIR"), "/assembled_settings.html"));
pub const EMBEDDED_LABS: &str = include_str!(concat!(env!("OUT_DIR"), "/assembled_labs.html"));
pub const EMBEDDED_CHAT: &str = include_str!(concat!(env!("OUT_DIR"), "/assembled_chat.html"));
pub const EMBEDDED_COMPONENTS: &str =
    include_str!(concat!(env!("OUT_DIR"), "/assembled_components.html"));
pub const EMBEDDED_COMPONENTS_V2: &str =
    include_str!(concat!(env!("OUT_DIR"), "/assembled_components_v2.html"));

pub fn dev_reload_enabled() -> bool {
    matches!(
        std::env::var("FDAI_CONSOLE_DEV_RELOAD")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("1" | "true" | "TRUE" | "yes" | "YES")
    )
}

pub fn embedded_domain_html(domain: &str) -> &'static str {
    match domain {
        "overview" => EMBEDDED_OVERVIEW,
        "operations" => EMBEDDED_OPERATIONS,
        "agents" => EMBEDDED_AGENTS,
        "governance" => EMBEDDED_GOVERNANCE,
        "evidence" => EMBEDDED_EVIDENCE,
        "settings" => EMBEDDED_SETTINGS,
        "chat" => EMBEDDED_CHAT,
        "components" => EMBEDDED_COMPONENTS,
        "components_v2" => EMBEDDED_COMPONENTS_V2,
        _ => EMBEDDED_LABS,
    }
}

pub fn domain_html(domain: &str) -> Cow<'static, str> {
    let embedded = embedded_domain_html(domain);
    if !dev_reload_enabled() {
        return Cow::Borrowed(embedded);
    }
    let normalized = match domain {
        "overview" | "operations" | "agents" | "governance" | "evidence" | "settings" | "labs"
        | "chat" | "components" | "components_v2" => domain,
        _ => "labs",
    };
    let templates_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("templates");
    let entry_rel = format!("{normalized}.html");
    match assemble_from_dir(&templates_root, &entry_rel, MAX_INCLUDE_DEPTH) {
        Ok(live_html) => Cow::Owned(live_html),
        Err(_) => Cow::Borrowed(embedded),
    }
}

pub fn asset_text(rel_asset_path: &str, embedded: &'static str) -> Cow<'static, str> {
    if !dev_reload_enabled() {
        return Cow::Borrowed(embedded);
    }
    let assets_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let Ok(clean_rel) = validate_fragment_rel_path(rel_asset_path) else {
        return Cow::Borrowed(embedded);
    };
    let Ok(canonical_root) = fs::canonicalize(&assets_root) else {
        return Cow::Borrowed(embedded);
    };
    let candidate = assets_root.join(&clean_rel);
    let Ok(canonical_file) = fs::canonicalize(&candidate) else {
        return Cow::Borrowed(embedded);
    };
    if !canonical_file.starts_with(&canonical_root) {
        return Cow::Borrowed(embedded);
    }
    match assemble_from_dir(
        &assets_root,
        &clean_rel.to_string_lossy(),
        MAX_INCLUDE_DEPTH,
    ) {
        Ok(text) => Cow::Owned(text),
        Err(_) => match fs::read_to_string(canonical_file) {
            Ok(text) => Cow::Owned(text),
            Err(_) => Cow::Borrowed(embedded),
        },
    }
}

pub fn validate_fragment_rel_path(rel: &str) -> Result<PathBuf, String> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return Err("empty fragment path".to_string());
    }
    if trimmed.contains('\\') || trimmed.starts_with('/') {
        return Err(format!("non-relative fragment path rejected: {trimmed}"));
    }
    let mut clean = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("path traversal rejected: {trimmed}"));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("empty normalized fragment path: {trimmed}"));
    }
    Ok(clean)
}

fn extract_include_path(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if let Some(rest) = trimmed
        .strip_prefix("<!-- @include:")
        .and_then(|s| s.strip_suffix("-->"))
    {
        return Some(rest.trim());
    }
    if let Some(rest) = trimmed
        .strip_prefix("/* @include:")
        .and_then(|s| s.strip_suffix("*/"))
    {
        return Some(rest.trim());
    }
    None
}

pub fn assemble_from_dir(
    templates_root: &Path,
    entry_rel: &str,
    max_depth: usize,
) -> Result<String, String> {
    let canonical_root = fs::canonicalize(templates_root)
        .map_err(|e| format!("cannot canonicalize templates root: {e}"))?;
    assemble_inner(&canonical_root, entry_rel, 0, max_depth)
}

fn assemble_inner(
    canonical_root: &Path,
    rel: &str,
    depth: usize,
    max_depth: usize,
) -> Result<String, String> {
    if depth > max_depth {
        return Err(format!(
            "max @include depth ({max_depth}) exceeded at {rel}"
        ));
    }
    let clean_rel = validate_fragment_rel_path(rel)?;
    let full_path = canonical_root.join(&clean_rel);
    let canonical_file = fs::canonicalize(&full_path)
        .map_err(|e| format!("cannot resolve fragment {}: {e}", clean_rel.display()))?;
    if !canonical_file.starts_with(canonical_root) {
        return Err(format!(
            "fragment escapes templates root: {}",
            clean_rel.display()
        ));
    }

    let content = fs::read_to_string(&canonical_file)
        .map_err(|e| format!("cannot read fragment {}: {e}", clean_rel.display()))?;

    if !content.contains("@include:") {
        return Ok(content);
    }

    let mut out = String::with_capacity(content.len());
    for chunk in content.split_inclusive('\n') {
        let (line_body, line_ending) = if let Some(s) = chunk.strip_suffix("\r\n") {
            (s, "\r\n")
        } else if let Some(s) = chunk.strip_suffix('\n') {
            (s, "\n")
        } else {
            (chunk, "")
        };

        if let Some(inc_rel) = extract_include_path(line_body) {
            let expanded = assemble_inner(canonical_root, inc_rel, depth + 1, max_depth)?;
            out.push_str(&expanded);
            if !expanded.ends_with('\n') && !line_ending.is_empty() {
                out.push_str(line_ending);
            }
        } else {
            out.push_str(chunk);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_fragment_rel_path_blocks_traversal_and_absolute() {
        assert!(validate_fragment_rel_path("../secret.txt").is_err());
        assert!(validate_fragment_rel_path("operations/../../etc/passwd").is_err());
        assert!(validate_fragment_rel_path("/etc/passwd").is_err());
        assert!(validate_fragment_rel_path("operations\\style.css").is_err());
        assert!(validate_fragment_rel_path("   ").is_err());
        assert_eq!(
            validate_fragment_rel_path("operations/panels/live.html").unwrap(),
            PathBuf::from("operations/panels/live.html")
        );
    }

    #[test]
    fn assemble_from_dir_expands_nested_includes_byte_identically_and_blocks_cycles() {
        let uniq = format!(
            "fdai_tpl_loader_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(uniq);
        let sub = root.join("demo");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("style.css"), "body { color: #111; }\n").unwrap();
        fs::write(sub.join("part.js"), "const x = 1;\n").unwrap();
        fs::write(
            root.join("demo.html"),
            "<style>\n<!-- @include: demo/style.css -->\n</style>\n<script>\n/* @include: demo/part.js */\n</script>\n",
        )
        .unwrap();

        let out = assemble_from_dir(&root, "demo.html", MAX_INCLUDE_DEPTH).unwrap();
        assert_eq!(
            out,
            "<style>\nbody { color: #111; }\n</style>\n<script>\nconst x = 1;\n</script>\n"
        );

        // Cycle detection fails closed
        fs::write(sub.join("a.html"), "<!-- @include: demo/b.html -->\n").unwrap();
        fs::write(sub.join("b.html"), "<!-- @include: demo/a.html -->\n").unwrap();
        let cycle_err = assemble_from_dir(&root, "demo/a.html", 4).unwrap_err();
        assert!(cycle_err.contains("max @include depth"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn all_ten_embedded_templates_match_live_disk_assembly_byte_for_byte() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("templates");
        for domain in [
            "overview",
            "operations",
            "agents",
            "governance",
            "evidence",
            "settings",
            "labs",
            "chat",
            "components",
            "components_v2",
        ] {
            let embedded = embedded_domain_html(domain);
            let disk = assemble_from_dir(&root, &format!("{domain}.html"), MAX_INCLUDE_DEPTH)
                .expect("disk assembly should succeed");
            assert_eq!(
                embedded.len(),
                disk.len(),
                "byte length mismatch for {domain}"
            );
            assert_eq!(embedded, disk, "content mismatch for {domain}");
        }
    }

    #[test]
    fn components_v2_is_a_distinct_embedded_domain_without_include_directives() {
        let v2 = embedded_domain_html("components_v2");
        assert_eq!(v2, EMBEDDED_COMPONENTS_V2);
        assert_ne!(v2, embedded_domain_html("components"));
        assert_ne!(v2, embedded_domain_html("labs"));
        assert_eq!(embedded_domain_html("unknown-domain"), EMBEDDED_LABS);
        assert!(v2.starts_with("<!doctype html>"));
        assert!(v2.contains("</body>"));
        // Self-contained single file: nothing for the assembler to expand.
        assert!(!v2.contains("@include:"));
        match domain_html("components_v2") {
            Cow::Borrowed(html) => assert_eq!(html, v2),
            Cow::Owned(html) => assert_eq!(html, v2),
        }
    }

    #[test]
    fn embedded_js_assets_match_manifest_assembly() {
        let assets_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let pairs: [(&str, &str); 5] = [
            ("js/fdai-console-shell.js", crate::assets::SHARED_SHELL_JS),
            ("js/fdai-console-live.js", crate::assets::LIVE_CLIENT_JS),
            (
                "js/fdai-console-i18n-catalog.js",
                crate::assets::I18N_CATALOG_JS,
            ),
            ("js/fdai-console-i18n.js", crate::assets::I18N_JS),
            ("js/fdai-chat-engine.js", crate::assets::CHAT_ENGINE_JS),
        ];
        for (rel, embedded) in pairs {
            let expanded = assemble_from_dir(&assets_root, rel, MAX_INCLUDE_DEPTH)
                .expect("JS manifest expansion should succeed");
            // Strip the single leading manifest comment line from expanded before comparing.
            let body = expanded
                .split_once('\n')
                .map_or(expanded.as_str(), |(_, rest)| rest);
            assert_eq!(body.len(), embedded.len(), "byte length mismatch for {rel}");
            assert_eq!(body, embedded, "assembled content mismatch for {rel}");
        }
    }

    #[test]
    fn all_ten_embedded_templates_have_balanced_script_tags_and_no_unresolved_include_directives() {
        for domain in [
            "overview",
            "operations",
            "agents",
            "governance",
            "evidence",
            "settings",
            "labs",
            "chat",
            "components",
            "components_v2",
        ] {
            let html = embedded_domain_html(domain);
            assert!(
                !html.contains("<!-- @include:") && !html.contains("/* @include:"),
                "unresolved @include directive in assembled template {domain}"
            );
            let open_scripts = html.matches("<script").count();
            let close_scripts = html.matches("</script>").count();
            assert_eq!(
                open_scripts, close_scripts,
                "unbalanced <script> tags in {domain}: open={open_scripts}, close={close_scripts}"
            );
        }
    }
}
