use std::env;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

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

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let dist_dir = manifest_dir.join("ui").join("dist");
    println!("cargo:rerun-if-changed={}", dist_dir.display());
    println!("cargo:rerun-if-changed=../../scripts/deployment/azure/deploy-console-azure.sh");

    let mut files = Vec::new();
    if dist_dir.is_dir() {
        collect_files(&dist_dir, &dist_dir, &mut files);
        for (_, abs) in &files {
            println!("cargo:rerun-if-changed={}", abs.display());
        }
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR must be set"));
    let dest = out_dir.join("embedded_spa.rs");
    let mut f = fs::File::create(&dest).expect("create embedded_spa.rs");
    writeln!(f, "pub const EMBEDDED_SPA_FILES: &[(&str, &[u8])] = &[").expect("write header");
    for (rel, abs) in &files {
        let abs_str = abs.to_string_lossy();
        writeln!(f, "    ({rel:?}, include_bytes!({abs_str:?})),").expect("write entry");
    }
    writeln!(f, "];").expect("write footer");
}
