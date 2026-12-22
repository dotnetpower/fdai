use std::env;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files(root, &path, out);
        } else if meta.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_posix = rel.to_string_lossy().replace('\\', "/");
                out.push((rel_posix, path));
            }
        }
    }
}

fn sanitize_short_sha(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase()
}

fn resolve_git_sha(manifest_dir: &Path) -> String {
    for key in ["FDAI_BUILD_SHA", "GITHUB_SHA"] {
        if let Ok(val) = env::var(key) {
            let cleaned = sanitize_short_sha(&val);
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }
    let output = Command::new("git")
        .args(["rev-parse", "--short=8", "HEAD"])
        .current_dir(manifest_dir)
        .output();
    if let Ok(out) = output {
        if out.status.success() {
            let cleaned = sanitize_short_sha(&String::from_utf8_lossy(&out.stdout));
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }
    String::new()
}

fn watch_git_head(manifest_dir: &Path) {
    let Some(repo_root) = manifest_dir.parent().and_then(Path::parent) else {
        return;
    };
    let git_dir = repo_root.join(".git");
    if !git_dir.is_dir() {
        return;
    }
    let head_path = git_dir.join("HEAD");
    if head_path.is_file() {
        println!("cargo:rerun-if-changed={}", head_path.display());
        if let Ok(head_content) = fs::read_to_string(&head_path) {
            if let Some(ref_rel) = head_content.trim().strip_prefix("ref: ") {
                let ref_path = git_dir.join(ref_rel.trim());
                if ref_path.is_file() {
                    println!("cargo:rerun-if-changed={}", ref_path.display());
                }
            }
        }
    }
    let packed_refs = git_dir.join("packed-refs");
    if packed_refs.is_file() {
        println!("cargo:rerun-if-changed={}", packed_refs.display());
    }
}

fn format_utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;

    // Howard Hinnant's civil-from-days algorithm (UTC Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn resolve_build_time() -> String {
    if let Ok(val) = env::var("FDAI_BUILD_TIME") {
        let trimmed = val.trim();
        if !trimmed.is_empty() && trimmed.len() <= 32 && trimmed.is_ascii() {
            return trimmed.to_string();
        }
    }
    format_utc_now()
}

fn emit_build_metadata(manifest_dir: &Path) {
    for key in [
        "FDAI_HUB_BUILD_VERSION",
        "FDAI_BUILD_SHA",
        "GITHUB_SHA",
        "FDAI_BUILD_TIME",
    ] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    watch_git_head(manifest_dir);

    let version = env::var("FDAI_HUB_BUILD_VERSION")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 64 && s.is_ascii())
        .unwrap_or_else(|| env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| String::from("0.0.0")));
    let git_sha = resolve_git_sha(manifest_dir);
    let build_time = resolve_build_time();

    println!("cargo:rustc-env=FDAI_HUB_VERSION={version}");
    println!("cargo:rustc-env=FDAI_HUB_GIT_SHA={git_sha}");
    println!("cargo:rustc-env=FDAI_HUB_BUILD_TIME={build_time}");
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    emit_build_metadata(&manifest_dir);
    let dist_dir = manifest_dir.join("ui").join("dist");
    println!("cargo:rerun-if-changed={}", dist_dir.display());
    println!("cargo:rerun-if-changed=../../scripts/deployment/azure/deploy-console-azure.sh");
    println!("cargo:rerun-if-changed=../../scripts/deployment/azure/deploy-lifecycle-hub-azure.sh");
    println!("cargo:rerun-if-changed=../../scripts/deployment/azure/console-installation-licensing.sh");

    let mut files = Vec::new();
    if dist_dir.is_dir() {
        collect_files(&dist_dir, &dist_dir, &mut files);
        for (_, abs) in &files {
            println!("cargo:rerun-if-changed={}", abs.display());
        }
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    let dest = out_dir.join("embedded_spa.rs");
    let mut f = fs::File::create(&dest)?;
    writeln!(f, "pub const EMBEDDED_SPA_FILES: &[(&str, &[u8])] = &[")?;
    for (rel, abs) in &files {
        let abs_str = abs.to_string_lossy();
        writeln!(f, "    ({rel:?}, include_bytes!({abs_str:?})),")?;
    }
    writeln!(f, "];")?;
    Ok(())
}
