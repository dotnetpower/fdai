// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

const TEMPLATE_DOMAINS: [&str; 10] = [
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
];

const MAX_INCLUDE_DEPTH: usize = 8;

const LOCKED_CORE_PANELS: [&str; 3] = ["audit", "dashboard", "settings-general"];

const ALL_PANELS: [&str; 73] = [
    // Overview (7)
    "dashboard",
    "resources",
    "operating-outcomes",
    "control-assurance",
    "verticals",
    "cost-governance",
    "llm-cost",
    // Operations (16)
    "live",
    "gpu",
    "change-history",
    "incidents",
    "code-security",
    "vulnerability-risk",
    "configuration-baselines",
    "hil-queue",
    "alert-quality",
    "detection-readiness",
    "workflow-apps",
    "processes",
    "scheduler-runs",
    "background-tasks",
    "change-requests",
    "change-calendar",
    // Agents (6)
    "agents",
    "pantheon",
    "handover",
    "agent-activity",
    "skills",
    "capabilities",
    // Governance (13)
    "rules",
    "trust-routing",
    "ontology",
    "scope",
    "architecture",
    "blast-radius",
    "promotion-gates",
    "change-policies",
    "workflow-builder",
    "automation-blueprints",
    "knowledge",
    "repositories",
    "documents",
    // Evidence (6)
    "audit",
    "trace",
    "rca",
    "browser-evidence",
    "conversation-search",
    "reports",
    // Chat (1)
    "command-deck-chat",
    // Labs (8)
    "labs",
    "aks-commerce",
    "assurance-twin",
    "forecast-learning",
    "conversation-assurance",
    "context-selection-comparisons",
    "agent-gateway",
    "threat-map",
    "components-overview",
    "components-drawer",
    "components-actions",
    "components-data",
    "components-chat",
    "components-visuals",
    // Settings (10)
    "settings-general",
    "settings-environment",
    "settings-provision",
    "settings-scope",
    "settings-models",
    "settings-runtime",
    "settings-iam",
    "settings-integrations",
    "settings-diagnostics",
    "settings-memory",
];

fn parse_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn fail_build(msg: &str) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1);
}

fn main() {
    println!("cargo:rerun-if-env-changed=FDAI_STENCIL_ENABLED_PANELS");
    println!("cargo:rerun-if-env-changed=FDAI_STENCIL_DISABLED_PANELS");
    println!("cargo:rerun-if-env-changed=FDAI_STENCIL_ID");
    println!("cargo:rerun-if-env-changed=FDAI_EDITION");
    println!("cargo:rerun-if-env-changed=FDAI_STENCIL_EDITION");
    println!("cargo:rerun-if-env-changed=FDAI_STENCIL_ENFORCE_INACTIVE_MENUS");

    let valid: BTreeSet<&str> = ALL_PANELS.iter().copied().collect();
    let mut active = false;

    if let Ok(raw_enabled) = std::env::var("FDAI_STENCIL_ENABLED_PANELS") {
        let trimmed = raw_enabled.trim();
        if !trimmed.is_empty() {
            active = true;
            let items = parse_csv(trimmed);
            if items.is_empty() {
                fail_build("FDAI_STENCIL_ENABLED_PANELS cannot be empty when set");
            }
            let mut chosen = BTreeSet::new();
            for item in &items {
                if !valid.contains(item.as_str()) {
                    fail_build(&format!(
                        "Unknown panel ID in FDAI_STENCIL_ENABLED_PANELS: '{item}'"
                    ));
                }
                chosen.insert(item.as_str());
            }
            for locked in LOCKED_CORE_PANELS {
                if !chosen.contains(locked) {
                    fail_build(&format!(
                        "Locked core panel '{locked}' must be included in FDAI_STENCIL_ENABLED_PANELS"
                    ));
                }
            }
        }
    }

    if let Ok(raw_disabled) = std::env::var("FDAI_STENCIL_DISABLED_PANELS") {
        let trimmed = raw_disabled.trim();
        if !trimmed.is_empty() {
            active = true;
            for item in parse_csv(trimmed) {
                if !valid.contains(item.as_str()) {
                    fail_build(&format!(
                        "Unknown panel ID in FDAI_STENCIL_DISABLED_PANELS: '{item}'"
                    ));
                }
                if LOCKED_CORE_PANELS.contains(&item.as_str()) {
                    fail_build(&format!(
                        "Locked core panel '{item}' cannot be listed in FDAI_STENCIL_DISABLED_PANELS"
                    ));
                }
            }
        }
    }

    if let Ok(raw_enforce) = std::env::var("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS") {
        let token = raw_enforce.trim().to_ascii_lowercase();
        if !token.is_empty() {
            match token.as_str() {
                "1" | "true" | "yes" | "on" => {}
                "0" | "false" | "no" | "off" => {
                    if active {
                        fail_build(
                            "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS cannot disable fail-closed enforcement when a Stencil is active",
                        );
                    }
                }
                _ => fail_build(&format!(
                    "Invalid FDAI_STENCIL_ENFORCE_INACTIVE_MENUS token: '{raw_enforce}'"
                )),
            }
        }
    }

    assemble_all_templates();
    embed_icons();
}

/// Puts the icons into the program. It names them by itself, so it must not depend on the files of the
/// folder it runs from, which can belong to another version.
fn embed_icons() {
    let manifest_dir = PathBuf::from(
        env::var("CARGO_MANIFEST_DIR")
            .unwrap_or_else(|_| fail_build("CARGO_MANIFEST_DIR is not set")),
    );
    let out_dir = PathBuf::from(
        env::var("OUT_DIR").unwrap_or_else(|_| fail_build("OUT_DIR is not set")),
    );
    let folders = [
        ("azure-icons", manifest_dir.join("../tools/architecture-diagrams/assets/azure")),
        ("agent-icons", manifest_dir.join("assets/agent-icons")),
        ("vendor-icons", manifest_dir.join("assets/vendor-icons")),
    ];
    let mut entries = Vec::new();
    for (route, folder) in &folders {
        println!("cargo:rerun-if-changed={}", folder.display());
        let files = fs::read_dir(folder)
            .unwrap_or_else(|e| fail_build(&format!("cannot read {}: {e}", folder.display())));
        for file in files.flatten() {
            let (name, path) = (file.file_name(), file.path());
            let Some(name) = name.to_str().filter(|n| n.ends_with(".svg")) else {
                continue;
            };
            println!("cargo:rerun-if-changed={}", path.display());
            let path = fs::canonicalize(&path)
                .unwrap_or_else(|e| fail_build(&format!("cannot find {}: {e}", path.display())));
            let key = format!("{route}/{name}");
            entries.push(format!("    ({key:?}, include_bytes!({:?})),\n", path.display().to_string()));
        }
    }
    entries.sort();
    let code = format!("pub static EMBEDDED_ICONS: &[(&str, &[u8])] = &[\n{}];\n", entries.concat());
    let out_path = out_dir.join("embedded_icons.rs");
    if fs::read_to_string(&out_path).ok().as_deref() != Some(code.as_str()) {
        fs::write(&out_path, code).unwrap_or_else(|e| fail_build(&format!("cannot write the icons: {e}")));
    }
}

fn validate_rel_path(rel: &str) -> Result<PathBuf, String> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return Err("empty @include path".to_string());
    }
    if trimmed.contains('\\') || trimmed.starts_with('/') {
        return Err(format!("invalid @include path (must be relative POSIX): {trimmed}"));
    }
    let mut clean = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("path traversal rejected in @include: {trimmed}"));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("empty normalized @include path: {trimmed}"));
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

fn assemble_entry(templates_root: &Path, rel: &str, depth: usize) -> Result<String, String> {
    if depth > MAX_INCLUDE_DEPTH {
        return Err(format!(
            "max @include depth ({MAX_INCLUDE_DEPTH}) exceeded at {rel}"
        ));
    }
    let clean_rel = validate_rel_path(rel)?;
    let full_path = templates_root.join(&clean_rel);
    println!("cargo:rerun-if-changed=templates/{}", clean_rel.display());

    let content = fs::read_to_string(&full_path)
        .map_err(|e| format!("cannot read {}: {e}", full_path.display()))?;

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
            let expanded = assemble_entry(templates_root, inc_rel, depth + 1)?;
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

fn assemble_all_templates() {
    let manifest_dir = PathBuf::from(
        env::var("CARGO_MANIFEST_DIR")
            .unwrap_or_else(|_| fail_build("CARGO_MANIFEST_DIR is not set")),
    );
    let out_dir = PathBuf::from(
        env::var("OUT_DIR").unwrap_or_else(|_| fail_build("OUT_DIR is not set")),
    );
    let templates_root = manifest_dir.join("templates");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=templates");
    println!("cargo:rerun-if-changed=assets/js");
    println!("cargo:rerun-if-changed=assets/js/shell");
    println!("cargo:rerun-if-changed=assets/js/live");
    println!("cargo:rerun-if-changed=assets/js/chat-engine");
    println!("cargo:rerun-if-changed=assets/js/i18n");
    println!("cargo:rerun-if-changed=assets/js/i18n-catalog");

    for domain in TEMPLATE_DOMAINS {
        let entry_rel = format!("{domain}.html");
        let assembled = assemble_entry(&templates_root, &entry_rel, 0)
            .unwrap_or_else(|e| fail_build(&format!("failed to assemble {entry_rel}: {e}")));
        let out_path = out_dir.join(format!("assembled_{domain}.html"));
        let needs_write = match fs::read_to_string(&out_path) {
            Ok(existing) => existing != assembled,
            Err(_) => true,
        };
        if needs_write {
            fs::write(&out_path, assembled)
                .unwrap_or_else(|e| fail_build(&format!("failed to write {}: {e}", out_path.display())));
        }
    }
}
