//! Binary & Entrypoint Reachable Image SCA (`reachability.rs`).
//!
//! Differentiates FDAI from Azure Container Registry / Defender by tracing from the container's
//! actual `Entrypoint` / `Cmd` binary through:
//! 1. ELF64 `DT_NEEDED` transitive shared library chains (`entrypoint -> libssl.so.3 -> libcrypto.so.3`)
//! 2. OS package file ownership maps (`/lib/apk/db/installed`, `/var/lib/dpkg/info/*.list`)
//! 3. Embedded static binary dependencies (Go `.go.buildinfo`, Rust `.dep-v0` inside entrypoint binary)
//! 4. In-image script imports (Python/Node/JS files when entrypoint invokes an interpreter)
//!
//! Result: `entrypoint_reachable` vs `code_reachable` vs `installed_unused`, cutting alert noise
//! by separating actually loaded runtime dependencies from dormant base-image packages.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_sca::reachability::{build_import_index, evaluate_dependency_reachability, SourceUnitRef};

use crate::extractors::{ElfBinaryInfo, ExtractedImageInventory, ExtractedImagePackage};
use crate::loader::LoadedImageManifest;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageReachabilityStatus {
    EntrypointReachable,
    CodeReachable,
    InstalledUnused,
}

impl ImageReachabilityStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EntrypointReachable => "entrypoint_reachable",
            Self::CodeReachable => "code_reachable",
            Self::InstalledUnused => "installed_unused",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ImageReachabilityIndex {
    pub entrypoint_binaries: Vec<String>,
    /// Normalized package name -> proof chain (e.g. `["usr/bin/app", "libssl.so.3", "openssl"]`).
    pub entrypoint_package_proofs: BTreeMap<String, Vec<String>>,
    /// Package normalized names imported by in-image app source files.
    pub code_reachable_packages: BTreeSet<String>,
}

fn resolve_executable_in_rootfs(
    raw_cmd: &str,
    working_dir: &str,
    inv: &ExtractedImageInventory,
) -> Option<String> {
    let trimmed = raw_cmd.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let candidates: Vec<String> = if trimmed.starts_with('/') {
        vec![trimmed.trim_start_matches('/').to_string()]
    } else {
        let wd = working_dir.trim().trim_matches('/');
        let mut c = Vec::new();
        if !wd.is_empty() {
            c.push(format!("{wd}/{trimmed}"));
        }
        c.push(trimmed.to_string());
        for dir in ["usr/local/bin", "usr/bin", "bin", "sbin", "usr/sbin"] {
            c.push(format!("{dir}/{trimmed}"));
        }
        c
    };
    candidates
        .into_iter()
        .find(|cand| inv.merged_files.contains_key(cand))
}

fn resolve_soname_to_elf<'a>(
    soname: &str,
    elf_by_basename: &'a BTreeMap<String, Vec<&'a ElfBinaryInfo>>,
) -> Vec<&'a ElfBinaryInfo> {
    elf_by_basename
        .get(soname)
        .cloned()
        .unwrap_or_default()
}

fn well_known_soname_os_packages(soname: &str) -> &'static [&'static str] {
    let low = soname.to_ascii_lowercase();
    if low.starts_with("libc.so")
        || low.starts_with("libm.so")
        || low.starts_with("libpthread.so")
        || low.starts_with("libdl.so")
        || low.starts_with("librt.so")
        || low.starts_with("libresolv.so")
        || low.starts_with("ld-linux")
    {
        &["glibc", "libc6", "musl"]
    } else if low.starts_with("libssl.so") || low.starts_with("libcrypto.so") {
        &["openssl", "libssl3", "libcrypto3", "libssl1.1"]
    } else if low.starts_with("libz.so") {
        &["zlib", "zlib1g"]
    } else if low.starts_with("libgcc_s.so") || low.starts_with("libstdc++.so") {
        &["gcc-12", "gcc-13", "gcc-14", "libgcc-s1", "libstdc++6", "libgcc"]
    } else if low.starts_with("libcurl.so") {
        &["curl", "libcurl4"]
    } else if low.starts_with("libsqlite3.so") {
        &["sqlite3", "libsqlite3-0"]
    } else {
        &[]
    }
}

/// Builds a deterministic entrypoint + ELF `DT_NEEDED` + in-image script reachability index.
#[must_use]
pub fn build_image_reachability_index(
    manifest: &LoadedImageManifest,
    inv: &ExtractedImageInventory,
) -> ImageReachabilityIndex {
    let mut out = ImageReachabilityIndex::default();

    let elf_by_path: BTreeMap<&str, &ElfBinaryInfo> = inv
        .elf_binaries
        .iter()
        .map(|e| (e.path.as_str(), e))
        .collect();
    let mut elf_by_basename: BTreeMap<String, Vec<&ElfBinaryInfo>> = BTreeMap::new();
    for elf in &inv.elf_binaries {
        if let Some(base) = elf.path.rsplit('/').next() {
            elf_by_basename
                .entry(base.to_string())
                .or_default()
                .push(elf);
        }
    }

    // 1. Resolve entrypoint + cmd executable targets.
    let mut cmd_tokens: Vec<String> = Vec::new();
    cmd_tokens.extend(manifest.config.entrypoint.iter().cloned());
    cmd_tokens.extend(manifest.config.cmd.iter().cloned());
    for tok in &cmd_tokens {
        // Handle shell form like `/bin/sh -c "/app/server --port 8080"`
        for sub in tok.split_whitespace() {
            let clean = sub.trim_matches(|c| matches!(c, '"' | '\'' | ';' | '&'));
            if let Some(resolved) =
                resolve_executable_in_rootfs(clean, &manifest.config.working_dir, inv)
            {
                if !out.entrypoint_binaries.contains(&resolved) {
                    out.entrypoint_binaries.push(resolved);
                }
            }
        }
    }

    // 2. BFS traverse ELF DT_NEEDED graph from every entrypoint binary.
    let mut visited_libs: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<(String, Vec<String>)> = VecDeque::new();

    for ep in &out.entrypoint_binaries {
        // Record packages directly owning the entrypoint file itself.
        if let Some(owners) = inv.file_to_packages.get(ep) {
            for pkg in owners {
                out.entrypoint_package_proofs
                    .entry(pkg.clone())
                    .or_insert_with(|| vec![ep.clone(), pkg.clone()]);
            }
        }
        if let Some(elf) = elf_by_path.get(ep.as_str()) {
            // Static Go runtime stdlib & Go/Rust dependencies compiled directly into entrypoint ELF are 100% reachable!
            if let Some(ref gver) = elf.go_version {
                out.entrypoint_package_proofs
                    .entry(String::from("stdlib"))
                    .or_insert_with(|| vec![ep.clone(), format!("go.buildinfo.stdlib:{gver}")]);
            }
            for (gmod, _) in &elf.go_modules {
                out.entrypoint_package_proofs
                    .entry(gmod.clone())
                    .or_insert_with(|| vec![ep.clone(), format!("go.buildinfo:{gmod}")]);
            }
            for (rcrate, _) in &elf.rust_auditable_crates {
                let norm = rcrate.to_ascii_lowercase().replace('_', "-");
                out.entrypoint_package_proofs
                    .entry(norm)
                    .or_insert_with(|| vec![ep.clone(), format!("cargo-auditable:{rcrate}")]);
            }
            for needed in &elf.dt_needed {
                if visited_libs.insert(needed.clone()) {
                    queue.push_back((needed.clone(), vec![ep.clone(), needed.clone()]));
                }
            }
        }
    }

    // 2. Follow symlinked shared libraries (`libssl.so.3 -> libssl.so.3.0.13`) up to 4 hops.
    let mut symlink_alias_by_base: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (p, mf) in &inv.merged_files {
        if mf.entry_type == b'2' && !mf.link_target.is_empty() {
            if let Some(src_base) = p.rsplit('/').next() {
                if let Some(dst_base) = mf.link_target.rsplit('/').next() {
                    if !dst_base.is_empty() && dst_base != src_base {
                        symlink_alias_by_base
                            .entry(src_base.to_string())
                            .or_default()
                            .push(dst_base.to_string());
                    }
                }
            }
        }
    }

    let mut bfs_steps = 0_usize;
    while let Some((soname, chain)) = queue.pop_front() {
        bfs_steps += 1;
        if bfs_steps > 2048 {
            break;
        }
        // Enqueue symlink targets (`libfoo.so.3 -> libfoo.so.3.1`) for full shared-lib resolution.
        if let Some(targets) = symlink_alias_by_base.get(&soname) {
            for tgt in targets {
                if chain.len() < 8 && visited_libs.insert(tgt.clone()) {
                    let mut next_chain = chain.clone();
                    next_chain.push(tgt.clone());
                    queue.push_back((tgt.clone(), next_chain));
                }
            }
        }
        // Map soname to owning OS packages (direct dpkg/apk ownership list + Distroless SONAME fallback).
        if let Some(owners) = inv.file_to_packages.get(&soname) {
            for pkg in owners {
                let mut proof = chain.clone();
                proof.push(format!("pkg:{pkg}"));
                out.entrypoint_package_proofs
                    .entry(pkg.clone())
                    .or_insert(proof);
            }
        }
        for &pkg in well_known_soname_os_packages(&soname) {
            let mut proof = chain.clone();
            proof.push(format!("soname-pkg:{pkg}"));
            out.entrypoint_package_proofs
                .entry(pkg.to_string())
                .or_insert(proof);
        }
        // Follow transitive DT_NEEDED of the shared library itself.
        for lib_elf in resolve_soname_to_elf(&soname, &elf_by_basename) {
            if let Some(owners) = inv.file_to_packages.get(&lib_elf.path) {
                for pkg in owners {
                    let mut proof = chain.clone();
                    proof.push(format!("pkg:{pkg}"));
                    out.entrypoint_package_proofs
                        .entry(pkg.clone())
                        .or_insert(proof);
                }
            }
            for trans in &lib_elf.dt_needed {
                if chain.len() < 8 && visited_libs.insert(trans.clone()) {
                    let mut next_chain = chain.clone();
                    next_chain.push(trans.clone());
                    queue.push_back((trans.clone(), next_chain));
                }
            }
        }
    }

    // 3. In-image source import reachability (Python / Node.js / Go / Rust / Java scripts).
    let mut owned_texts: Vec<(String, String)> = Vec::new();
    for (p, mf) in &inv.merged_files {
        let low = p.to_ascii_lowercase();
        if (low.ends_with(".py")
            || low.ends_with(".js")
            || low.ends_with(".ts")
            || low.ends_with(".mjs")
            || low.ends_with(".cjs"))
            && !low.contains("node_modules/")
            && !low.contains("site-packages/")
            && !mf.data.is_empty()
            && mf.data.len() <= 256 * 1024
        {
            if let Ok(txt) = std::str::from_utf8(&mf.data) {
                owned_texts.push((p.clone(), txt.to_string()));
            }
        }
    }
    if !owned_texts.is_empty() {
        let refs: Vec<SourceUnitRef<'_>> = owned_texts
            .iter()
            .map(|(f, c)| SourceUnitRef {
                file: f.as_str(),
                content: c.as_str(),
            })
            .collect();
        let imp_idx = build_import_index(&refs);
        for pkg in &inv.packages {
            let (st, _) = evaluate_dependency_reachability(&pkg.dep, &imp_idx);
            if st == analyzer_sca::reachability::CodeReachabilityStatus::Reachable {
                out.code_reachable_packages
                    .insert(pkg.dep.normalized_name.clone());
            }
        }
    }

    out
}

/// Evaluates an extracted image package against the binary/code reachability index.
#[must_use]
pub fn evaluate_image_package_reachability(
    pkg: &ExtractedImagePackage,
    index: &ImageReachabilityIndex,
) -> (ImageReachabilityStatus, Vec<String>) {
    if let Some(proof) = index
        .entrypoint_package_proofs
        .get(&pkg.dep.normalized_name)
    {
        return (ImageReachabilityStatus::EntrypointReachable, proof.clone());
    }
    if index
        .code_reachable_packages
        .contains(&pkg.dep.normalized_name)
    {
        return (
            ImageReachabilityStatus::CodeReachable,
            vec![format!("import:{}", pkg.dep.name)],
        );
    }
    (ImageReachabilityStatus::InstalledUnused, Vec::new())
}
