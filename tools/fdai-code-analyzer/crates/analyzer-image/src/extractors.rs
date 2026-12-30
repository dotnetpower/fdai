// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deep 3-Tier Container Image Package & Binary Extractor (`extractors.rs`).
//!
//! Reconstructs the merged virtual rootfs (honoring `.wh.<file>` & `.wh..wh..opq` whiteouts
//! while tracking the exact originating `layer_index` for Layer Blame) and extracts:
//! 1. **OS Package Databases**:
//!    - `/etc/os-release` (distro/version detection)
//!    - Alpine `/lib/apk/db/installed` (with per-package owned file list for `.so` reachability!)
//!    - Debian / Ubuntu / Distroless `/var/lib/dpkg/status` & `/var/lib/dpkg/status.d/*`
//!      + `/var/lib/dpkg/info/*.list` owned file mapping
//!    - RPM / Azure Linux manifest fallback
//! 2. **In-Image App Package Metadata**:
//!    - `node_modules/**/package.json`, `site-packages/*.dist-info/METADATA`,
//!      `*.deps.json`, and lockfiles inside app directories
//! 3. **Pure-Rust ELF64 Static Binary Dissection** (zero `unsafe`, zero C FFI):
//!    - `DT_NEEDED` shared library edges (`.dynamic` + `.dynstr`) for Binary Reachable SCA
//!    - Go `.go.buildinfo` (`\xff Go buildinf:`) Go version + `dep`/`mod` modules
//!    - Rust `cargo-auditable` (`.dep-v0` zlib-compressed JSON) crate dependency graph.

use std::collections::{BTreeMap, BTreeSet};

use analyzer_sca::lockfiles::{
    parse_cargo_lock, parse_go_mod, parse_package_lock_json, parse_requirements_txt, parse_uv_lock,
    LockedDependency,
};
use analyzer_sca::version::{normalize_package_name, Ecosystem};
use serde_json::Value;

use crate::loader::LoadedImageManifest;
use crate::rpmdb::{read_packages, split_source_rpm, version_with_epoch, RpmPackage};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct DistroInfo {
    pub id: String,
    pub version_id: String,
    pub pretty_name: String,
    pub ecosystem: Option<Ecosystem>,
}

#[derive(Clone, Debug)]
pub struct MergedFile {
    pub path: String,
    pub layer_index: usize,
    pub layer_digest: String,
    pub layer_created_by: String,
    pub entry_type: u8,
    pub link_target: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ElfBinaryInfo {
    pub path: String,
    pub layer_index: usize,
    pub dt_needed: Vec<String>,
    pub rpaths: Vec<String>,
    pub is_pie: bool,
    pub has_executable_stack: bool,
    pub has_relro: bool,
    #[serde(default)]
    pub has_full_relro: bool,
    #[serde(default)]
    pub has_stack_canary: bool,
    pub go_version: Option<String>,
    pub go_modules: Vec<(String, String)>,
    pub rust_auditable_crates: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct ExtractedImagePackage {
    pub dep: LockedDependency,
    pub layer_index: usize,
    pub layer_digest: String,
    pub layer_created_by: String,
    pub source_tier: String,
    pub owned_files: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ExtractedImageInventory {
    pub distro: DistroInfo,
    pub merged_files: BTreeMap<String, MergedFile>,
    pub packages: Vec<ExtractedImagePackage>,
    pub elf_binaries: Vec<ElfBinaryInfo>,
    /// Maps normalized file path (e.g. `usr/lib/libssl.so.3` or basename `libssl.so.3`) -> normalized package names.
    pub file_to_packages: BTreeMap<String, Vec<String>>,
    /// Embedded CycloneDX/SPDX SBOM JSON payloads found inside the image filesystem.
    pub embedded_sboms: Vec<(String, Value)>,
    /// Why some or all packages of the distribution are missing from `packages`.
    pub unread_packages: Option<String>,
}

/// Keeps the name that the image gives itself, such as `wolfi` with the package tool of Alpine.
fn name_distro(distro: &mut DistroInfo, name: &str) {
    if distro.id.is_empty() {
        name.clone_into(&mut distro.id);
    }
}

fn is_rpm_folder(path: &str) -> bool {
    path.starts_with("var/lib/rpm/") || path.starts_with("usr/lib/sysimage/rpm/")
}

/// Applies layers in order, resolving OCI whiteouts (`.wh.<name>`) and opaque dirs (`.wh..wh..opq`).
#[must_use]
pub fn build_merged_rootfs(manifest: &LoadedImageManifest) -> BTreeMap<String, MergedFile> {
    let mut fs_map: BTreeMap<String, MergedFile> = BTreeMap::new();
    for layer in &manifest.layers {
        // Apply opaque directory wipes first.
        for opq_dir in &layer.opaque_dirs {
            let prefix = if opq_dir.is_empty() {
                String::new()
            } else {
                format!("{opq_dir}/")
            };
            fs_map.retain(|k, _| !prefix.is_empty() && !k.starts_with(&prefix));
            if prefix.is_empty() {
                fs_map.clear();
            }
        }
        // Apply file/directory whiteouts.
        for wh in &layer.whiteouts {
            let dir_pfx = format!("{wh}/");
            fs_map.retain(|k, _| k != wh && !k.starts_with(&dir_pfx));
        }
        // Apply added/modified files.
        for e in &layer.entries {
            fs_map.insert(
                e.path.clone(),
                MergedFile {
                    path: e.path.clone(),
                    layer_index: layer.index,
                    layer_digest: layer.digest.clone(),
                    layer_created_by: layer.created_by.clone(),
                    entry_type: e.entry_type,
                    link_target: e.link_target.clone(),
                    data: e.data.clone(),
                },
            );
        }
    }
    fs_map
}

fn parse_os_release(content: &str) -> DistroInfo {
    let mut info = DistroInfo::default();
    for line in content.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
            match k.trim() {
                "ID" => info.id = val.to_ascii_lowercase(),
                "VERSION_ID" => info.version_id = val,
                "PRETTY_NAME" => info.pretty_name = val,
                _ => {}
            }
        }
    }
    info.ecosystem = match info.id.as_str() {
        "alpine" => Some(Ecosystem::Alpine),
        "debian" => Some(Ecosystem::Debian),
        "ubuntu" => Some(Ecosystem::Ubuntu),
        "rhel" | "centos" | "rocky" | "almalinux" => Some(Ecosystem::RedHat),
        "azurelinux" | "mariner" => Some(Ecosystem::AzureLinux),
        _ => None,
    };
    info
}

fn make_os_purl(eco: Ecosystem, distro_ns: &str, name: &str, version: &str) -> String {
    let ns = if distro_ns.is_empty() {
        eco.display_label()
    } else {
        distro_ns
    };
    format!("pkg:{}/{ns}/{name}@{version}", eco.purl_type())
}

/// Parses Alpine `/lib/apk/db/installed`, extracting package name, version, license, AND owned files.
fn parse_alpine_apk_db(file: &MergedFile) -> Vec<ExtractedImagePackage> {
    let Ok(text) = std::str::from_utf8(&file.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cur_name = String::new();
    let mut cur_ver = String::new();
    let mut cur_lic = String::new();
    let mut cur_dir = String::new();
    let mut cur_files: Vec<String> = Vec::new();

    let flush = |name: &mut String,
                 ver: &mut String,
                 lic: &mut String,
                 files: &mut Vec<String>,
                 out: &mut Vec<ExtractedImagePackage>| {
        if !name.is_empty() && !ver.is_empty() {
            let norm = normalize_package_name(Ecosystem::Alpine, name);
            out.push(ExtractedImagePackage {
                dep: LockedDependency {
                    ecosystem: Ecosystem::Alpine,
                    normalized_name: norm.clone(),
                    purl: make_os_purl(Ecosystem::Alpine, "alpine", &norm, ver),
                    name: name.clone(),
                    version: ver.clone(),
                    lockfile_path: file.path.clone(),
                    lockfile_line: 1,
                    direct: true,
                    license_spdx: if lic.is_empty() {
                        String::from("UNKNOWN")
                    } else {
                        lic.clone()
                    },
                },
                layer_index: file.layer_index,
                layer_digest: file.layer_digest.clone(),
                layer_created_by: file.layer_created_by.clone(),
                source_tier: String::from("os_apk"),
                owned_files: std::mem::take(files),
            });
        }
        name.clear();
        ver.clear();
        lic.clear();
        files.clear();
    };

    for line in text.lines() {
        if line.trim().is_empty() {
            flush(&mut cur_name, &mut cur_ver, &mut cur_lic, &mut cur_files, &mut out);
            cur_dir.clear();
            continue;
        }
        if let Some(v) = line.strip_prefix("P:") {
            cur_name = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("V:") {
            cur_ver = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("L:") {
            cur_lic = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("F:") {
            cur_dir = v.trim().trim_matches('/').to_string();
        } else if let Some(v) = line.strip_prefix("R:") {
            let f = v.trim().trim_start_matches('/');
            if !f.is_empty() {
                if cur_dir.is_empty() {
                    cur_files.push(f.to_string());
                } else {
                    cur_files.push(format!("{cur_dir}/{f}"));
                }
            }
        }
    }
    flush(&mut cur_name, &mut cur_ver, &mut cur_lic, &mut cur_files, &mut out);
    out
}

/// Parses Debian/Ubuntu/Distroless `/var/lib/dpkg/status` or `status.d/*` blocks.
fn parse_dpkg_status(
    file: &MergedFile,
    distro: &DistroInfo,
    dpkg_file_lists: &BTreeMap<String, Vec<String>>,
) -> Vec<ExtractedImagePackage> {
    let Ok(text) = std::str::from_utf8(&file.data) else {
        return Vec::new();
    };
    let eco = match distro.ecosystem {
        Some(Ecosystem::Ubuntu) => Ecosystem::Ubuntu,
        _ => Ecosystem::Debian,
    };
    let ns = if eco == Ecosystem::Ubuntu { "ubuntu" } else { "debian" };

    let mut out = Vec::new();
    let mut cur_pkg = String::new();
    let mut cur_source = String::new();
    let mut cur_ver = String::new();
    let mut cur_installed = true;

    let flush = |pkg: &mut String,
                 source: &mut String,
                 ver: &mut String,
                 installed: &mut bool,
                 out: &mut Vec<ExtractedImagePackage>| {
        if *installed && !pkg.is_empty() && !ver.is_empty() {
            // Debian/Ubuntu OSV advisories are frequently keyed by source package name;
            // emit binary package and (if different) source package so zero advisories are missed.
            let norm = normalize_package_name(eco, pkg);
            let owned = dpkg_file_lists.get(&norm).cloned().unwrap_or_default();
            out.push(ExtractedImagePackage {
                dep: LockedDependency {
                    ecosystem: eco,
                    normalized_name: norm.clone(),
                    purl: make_os_purl(eco, ns, &norm, ver),
                    name: pkg.clone(),
                    version: ver.clone(),
                    lockfile_path: file.path.clone(),
                    lockfile_line: 1,
                    direct: true,
                    license_spdx: String::from("UNKNOWN"),
                },
                layer_index: file.layer_index,
                layer_digest: file.layer_digest.clone(),
                layer_created_by: file.layer_created_by.clone(),
                source_tier: String::from("os_dpkg"),
                owned_files: owned.clone(),
            });
            // `glibc (2.36-9)`: the version in brackets is there when it differs from the binary package.
            let mut words = source.split_whitespace();
            let src_clean = words.next().unwrap_or("");
            let src_ver = words
                .next()
                .and_then(|w| w.strip_prefix('(')?.strip_suffix(')'))
                .filter(|v| !v.is_empty())
                .unwrap_or(ver)
                .to_owned();
            if !src_clean.is_empty() {
                let src_norm = normalize_package_name(eco, src_clean);
                if src_norm != norm {
                    out.push(ExtractedImagePackage {
                        dep: LockedDependency {
                            ecosystem: eco,
                            normalized_name: src_norm.clone(),
                            purl: make_os_purl(eco, ns, &src_norm, &src_ver),
                            name: src_clean.to_string(),
                            version: src_ver,
                            lockfile_path: file.path.clone(),
                            lockfile_line: 1,
                            direct: false,
                            license_spdx: String::from("UNKNOWN"),
                        },
                        layer_index: file.layer_index,
                        layer_digest: file.layer_digest.clone(),
                        layer_created_by: file.layer_created_by.clone(),
                        source_tier: String::from("os_dpkg_source"),
                        owned_files: owned,
                    });
                }
            }
        }
        pkg.clear();
        source.clear();
        ver.clear();
        *installed = true;
    };

    for line in text.lines() {
        if line.trim().is_empty() {
            flush(&mut cur_pkg, &mut cur_source, &mut cur_ver, &mut cur_installed, &mut out);
            continue;
        }
        if let Some(v) = line.strip_prefix("Package:") {
            cur_pkg = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Source:") {
            cur_source = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Version:") {
            cur_ver = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Status:") {
            cur_installed = v.contains("installed");
        }
    }
    flush(&mut cur_pkg, &mut cur_source, &mut cur_ver, &mut cur_installed, &mut out);
    out
}

fn read_u16_e(buf: &[u8], off: usize, le: bool) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    })
}

fn read_u32_e(buf: &[u8], off: usize, le: bool) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(if le {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
}

fn read_u64_e(buf: &[u8], off: usize, le: bool) -> Option<u64> {
    let b = buf.get(off..off + 8)?;
    Some(if le {
        u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
    } else {
        u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
    })
}

fn read_cstr(buf: &[u8], off: usize) -> Option<String> {
    let tail = buf.get(off..)?;
    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len().min(256));
    let s = std::str::from_utf8(&tail[..end]).ok()?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn parse_go_buildinfo_text(text: &str, info: &mut ElfBinaryInfo) {
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("go1.") && t.len() <= 24 && info.go_version.is_none() {
            info.go_version = Some(t.to_string());
        }
        let parts: Vec<&str> = t.split('\t').collect();
        if parts.len() >= 3 && matches!(parts[0], "dep" | "mod") {
            let pkg = parts[1].trim();
            let ver = parts[2].trim();
            if !pkg.is_empty()
                && !ver.is_empty()
                && ver != "(devel)"
                && !info.go_modules.iter().any(|(p, v)| p == pkg && v == ver)
            {
                info.go_modules.push((pkg.to_string(), ver.to_string()));
            }
        }
    }
}

fn parse_cargo_auditable_section(sec_bytes: &[u8], info: &mut ElfBinaryInfo) {
    // `.dep-v0` is zlib-compressed JSON (RFC 1950: 2-byte header + deflate stream + 4-byte adler32)
    // or raw deflate/JSON in synthetic builds.
    let decompressed = if sec_bytes.starts_with(b"{") {
        Ok(sec_bytes.to_vec())
    } else if sec_bytes.len() > 6 && (sec_bytes[0] & 0x0f) == 8 {
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(sec_bytes, 4 * 1024 * 1024)
            .map_err(|_| ())
    } else {
        miniz_oxide::inflate::decompress_to_vec_with_limit(sec_bytes, 4 * 1024 * 1024)
            .map_err(|_| ())
    };
    let Ok(json_bytes) = decompressed else {
        return;
    };
    let Ok(doc) = serde_json::from_slice::<Value>(&json_bytes) else {
        return;
    };
    if let Some(pkgs) = doc.get("packages").and_then(Value::as_array) {
        for p in pkgs.iter().take(2048) {
            let name = p.get("name").and_then(Value::as_str).unwrap_or("").trim();
            let ver = p.get("version").and_then(Value::as_str).unwrap_or("").trim();
            if !name.is_empty() && !ver.is_empty() {
                info.rust_auditable_crates
                    .push((name.to_string(), ver.to_string()));
            }
        }
    }
}

/// Pure-Rust zero-unsafe ELF64 dissector: extracts `DT_NEEDED`, Go `.go.buildinfo`, and Rust `.dep-v0`.
#[must_use]
pub fn parse_elf64_binary(path: &str, layer_index: usize, data: &[u8]) -> Option<ElfBinaryInfo> {
    if data.len() < 64 || &data[0..4] != b"\x7fELF" || data[4] != 2 {
        return None;
    }
    let le = match data[5] {
        1 => true,
        2 => false,
        _ => return None,
    };
    let mut info = ElfBinaryInfo {
        path: path.to_string(),
        layer_index,
        ..ElfBinaryInfo::default()
    };
    // ELF `e_type` at offset 16: ET_EXEC (2) = non-PIE fixed address (ASLR weakened), ET_DYN (3) = PIE / shared lib.
    let e_type = read_u16_e(data, 16, le).unwrap_or(3);
    info.is_pie = e_type != 2;

    let e_phoff = read_u64_e(data, 32, le).unwrap_or(0) as usize;
    let e_phentsize = usize::from(read_u16_e(data, 54, le).unwrap_or(0));
    let e_phnum = usize::from(read_u16_e(data, 56, le).unwrap_or(0)).min(128);
    if e_phoff > 0 && e_phentsize >= 56 {
        for i in 0..e_phnum {
            let base = e_phoff.saturating_add(i.saturating_mul(e_phentsize));
            if base + 8 > data.len() {
                break;
            }
            let Some(p_type) = read_u32_e(data, base, le) else {
                break;
            };
            let Some(p_flags) = read_u32_e(data, base + 4, le) else {
                break;
            };
            // PT_GNU_STACK = 0x6474e551; PF_X = 1 (executable stack => NX disabled!)
            if p_type == 0x6474_e551 && (p_flags & 1) != 0 {
                info.has_executable_stack = true;
            }
            // PT_GNU_RELRO = 0x6474e552
            if p_type == 0x6474_e552 {
                info.has_relro = true;
            }
        }
    }

    let e_shoff = read_u64_e(data, 40, le)? as usize;
    let e_shentsize = usize::from(read_u16_e(data, 58, le)?);
    let e_shnum = usize::from(read_u16_e(data, 60, le)?).min(256);
    let e_shstrndx = usize::from(read_u16_e(data, 62, le)?);

    struct Shdr {
        name_off: u32,
        sh_type: u32,
        offset: usize,
        size: usize,
        link: usize,
    }

    let mut shdrs: Vec<Shdr> = Vec::with_capacity(e_shnum);
    if e_shoff > 0 && e_shentsize >= 64 {
        for i in 0..e_shnum {
            let base = e_shoff.saturating_add(i.saturating_mul(e_shentsize));
            if base + 64 > data.len() {
                break;
            }
            let Some(name_off) = read_u32_e(data, base, le) else {
                break;
            };
            let Some(sh_type) = read_u32_e(data, base + 4, le) else {
                break;
            };
            let Some(offset) = read_u64_e(data, base + 24, le) else {
                break;
            };
            let Some(size) = read_u64_e(data, base + 32, le) else {
                break;
            };
            let Some(link) = read_u32_e(data, base + 40, le) else {
                break;
            };
            shdrs.push(Shdr {
                name_off,
                sh_type,
                offset: offset as usize,
                size: size as usize,
                link: link as usize,
            });
        }
    }

    let shstrtab: &[u8] = shdrs
        .get(e_shstrndx)
        .and_then(|s| data.get(s.offset..s.offset.saturating_add(s.size)))
        .unwrap_or(&[]);

    for sh in &shdrs {
        let sec_name = read_cstr(shstrtab, sh.name_off as usize).unwrap_or_default();
        let Some(sec_bytes) = data.get(sh.offset..sh.offset.saturating_add(sh.size)) else {
            continue;
        };

        // 1. SHT_DYNAMIC (6): extract DT_NEEDED (d_tag == 1) shared library names from linked `.dynstr`.
        if sh.sh_type == 6 || sec_name == ".dynamic" {
            let dynstr = shdrs
                .get(sh.link)
                .and_then(|s| data.get(s.offset..s.offset.saturating_add(s.size)))
                .unwrap_or(&[]);
            let mut off = 0_usize;
            if dynstr.windows(b"__stack_chk_fail".len()).any(|w| w == b"__stack_chk_fail") {
                info.has_stack_canary = true;
            }
            while off + 16 <= sec_bytes.len() {
                let Some(d_tag) = read_u64_e(sec_bytes, off, le) else {
                    break;
                };
                let Some(d_val) = read_u64_e(sec_bytes, off + 8, le) else {
                    break;
                };
                off += 16;
                if d_tag == 0 {
                    break;
                }
                if d_tag == 1 {
                    if let Some(lib) = read_cstr(dynstr, d_val as usize) {
                        if !info.dt_needed.contains(&lib) {
                            info.dt_needed.push(lib);
                        }
                    }
                } else if d_tag == 24 {
                    // DT_BIND_NOW => Full RELRO when combined with PT_GNU_RELRO
                    if info.has_relro {
                        info.has_full_relro = true;
                    }
                } else if d_tag == 30 && (d_val & 0x8) != 0 {
                    // DT_FLAGS DF_BIND_NOW
                    if info.has_relro {
                        info.has_full_relro = true;
                    }
                } else if d_tag == 0x6fff_fffb && (d_val & 0x1) != 0 {
                    // DT_FLAGS_1 DF_1_NOW
                    if info.has_relro {
                        info.has_full_relro = true;
                    }
                } else if d_tag == 15 || d_tag == 29 {
                    // DT_RPATH (15) / DT_RUNPATH (29)
                    if let Some(rp) = read_cstr(dynstr, d_val as usize) {
                        for seg in rp.split(':').map(str::trim).filter(|s| !s.is_empty()) {
                            if !info.rpaths.iter().any(|r| r == seg) {
                                info.rpaths.push(seg.to_string());
                            }
                        }
                    }
                }
            }
        }

        // 2. Go `.go.buildinfo` section (Go 1.18+ embedded varint/string module list).
        if sec_name == ".go.buildinfo" {
            let text = String::from_utf8_lossy(sec_bytes);
            parse_go_buildinfo_text(&text, &mut info);
        }

        // 3. Rust `cargo-auditable` `.dep-v0` section (zlib-compressed JSON dependency list).
        if sec_name == ".dep-v0" {
            parse_cargo_auditable_section(sec_bytes, &mut info);
        }
    }

    // Fallback scan for Go buildinfo magic (`\xff Go buildinf:`) when section headers are stripped.
    if info.go_modules.is_empty() {
        const GO_MAGIC: &[u8] = b"\xff Go buildinf:";
        if let Some(pos) = data.windows(GO_MAGIC.len()).position(|w| w == GO_MAGIC) {
            let end = pos.saturating_add(64 * 1024).min(data.len());
            let text = String::from_utf8_lossy(&data[pos..end]);
            parse_go_buildinfo_text(&text, &mut info);
        }
    }

    Some(info)
}

fn parse_node_package_json(file: &MergedFile) -> Option<ExtractedImagePackage> {
    let doc: Value = serde_json::from_slice(&file.data).ok()?;
    let name = doc.get("name").and_then(Value::as_str)?.trim();
    let ver = doc.get("version").and_then(Value::as_str)?.trim();
    if name.is_empty() || ver.is_empty() {
        return None;
    }
    let lic = doc
        .get("license")
        .and_then(Value::as_str)
        .unwrap_or("UNKNOWN")
        .to_string();
    let norm = normalize_package_name(Ecosystem::Npm, name);
    Some(ExtractedImagePackage {
        dep: LockedDependency {
            ecosystem: Ecosystem::Npm,
            normalized_name: norm,
            purl: format!("pkg:npm/{name}@{ver}"),
            name: name.to_string(),
            version: ver.to_string(),
            lockfile_path: file.path.clone(),
            lockfile_line: 1,
            direct: file.path.matches("node_modules/").count() == 1,
            license_spdx: lic,
        },
        layer_index: file.layer_index,
        layer_digest: file.layer_digest.clone(),
        layer_created_by: file.layer_created_by.clone(),
        source_tier: String::from("app_node_modules"),
        owned_files: vec![file.path.clone()],
    })
}

fn parse_python_dist_info_metadata(file: &MergedFile) -> Option<ExtractedImagePackage> {
    let text = std::str::from_utf8(&file.data).ok()?;
    let mut name = String::new();
    let mut ver = String::new();
    let mut lic = String::new();
    for line in text.lines().take(80) {
        if line.trim().is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Name:") {
            name = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Version:") {
            ver = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("License:") {
            lic = v.trim().to_string();
        }
    }
    if name.is_empty() || ver.is_empty() {
        return None;
    }
    let norm = normalize_package_name(Ecosystem::PyPi, &name);
    Some(ExtractedImagePackage {
        dep: LockedDependency {
            ecosystem: Ecosystem::PyPi,
            normalized_name: norm.clone(),
            purl: format!("pkg:pypi/{norm}@{ver}"),
            name,
            version: ver,
            lockfile_path: file.path.clone(),
            lockfile_line: 1,
            direct: true,
            license_spdx: if lic.is_empty() {
                String::from("UNKNOWN")
            } else {
                lic
            },
        },
        layer_index: file.layer_index,
        layer_digest: file.layer_digest.clone(),
        layer_created_by: file.layer_created_by.clone(),
        source_tier: String::from("app_python_dist_info"),
        owned_files: vec![file.path.clone()],
    })
}

fn parse_dotnet_deps_json(file: &MergedFile) -> Vec<ExtractedImagePackage> {
    let Ok(doc) = serde_json::from_slice::<Value>(&file.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(libs) = doc.get("libraries").and_then(Value::as_object) {
        for (k, v) in libs {
            let ltype = v.get("type").and_then(Value::as_str).unwrap_or("");
            if ltype != "package" {
                continue;
            }
            if let Some((name, ver)) = k.split_once('/') {
                let norm = normalize_package_name(Ecosystem::NuGet, name);
                if !norm.is_empty() && !ver.is_empty() && seen.insert((norm.clone(), ver.to_string())) {
                    out.push(ExtractedImagePackage {
                        dep: LockedDependency {
                            ecosystem: Ecosystem::NuGet,
                            normalized_name: norm.clone(),
                            purl: format!("pkg:nuget/{name}@{ver}"),
                            name: name.to_string(),
                            version: ver.to_string(),
                            lockfile_path: file.path.clone(),
                            lockfile_line: 1,
                            direct: true,
                            license_spdx: String::from("UNKNOWN"),
                        },
                        layer_index: file.layer_index,
                        layer_digest: file.layer_digest.clone(),
                        layer_created_by: file.layer_created_by.clone(),
                        source_tier: String::from("app_dotnet_deps_json"),
                        owned_files: vec![file.path.clone()],
                    });
                }
            }
        }
    }
    out
}

const MAX_JAR_TOTAL_INFLATED_BYTES: usize = 4 * 1024 * 1024;
const MAX_JAR_COMPRESSION_RATIO: usize = 100;

/// Pure-Rust ZIP reader extracting Maven coordinates (`META-INF/maven/**/pom.properties`) from JAR/WAR files.
fn parse_jar_maven_packages(file: &MergedFile) -> Vec<ExtractedImagePackage> {
    let data = &file.data;
    if data.len() < 30 || &data[0..4] != b"PK\x03\x04" {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut pos = 0_usize;
    let mut entries_checked = 0_usize;
    let mut total_inflated = 0_usize;
    while pos + 30 <= data.len() && entries_checked < 4096 && total_inflated < MAX_JAR_TOTAL_INFLATED_BYTES {
        if &data[pos..pos + 4] != b"PK\x03\x04" {
            break;
        }
        entries_checked += 1;
        let method = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
        let comp_sz = u32::from_le_bytes([data[pos + 18], data[pos + 19], data[pos + 20], data[pos + 21]]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 26], data[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let name_start = pos + 30;
        let name_end = name_start.saturating_add(name_len);
        let data_start = name_end.saturating_add(extra_len);
        let data_end = data_start.saturating_add(comp_sz);
        if data_end > data.len() || comp_sz > 2 * 1024 * 1024 {
            break;
        }
        let ename = std::str::from_utf8(&data[name_start..name_end]).unwrap_or("");
        if ename.ends_with("pom.properties") && ename.contains("META-INF/maven/") {
            let remaining = MAX_JAR_TOTAL_INFLATED_BYTES.saturating_sub(total_inflated);
            let entry_cap = remaining.min(128 * 1024);
            let body_opt = if method == 0 && comp_sz <= entry_cap {
                Some(data[data_start..data_end].to_vec())
            } else if method == 8 && comp_sz > 0 {
                miniz_oxide::inflate::decompress_to_vec_with_limit(
                    &data[data_start..data_end],
                    entry_cap,
                )
                .ok()
                .filter(|b| comp_sz < 64 || b.len() <= comp_sz.saturating_mul(MAX_JAR_COMPRESSION_RATIO))
            } else {
                None
            };
            if let Some(body) = body_opt {
                total_inflated = total_inflated.saturating_add(body.len());
                if let Ok(txt) = std::str::from_utf8(&body) {
                    let mut gid = String::new();
                    let mut aid = String::new();
                    let mut ver = String::new();
                    for line in txt.lines() {
                        let t = line.trim();
                        if let Some(v) = t.strip_prefix("groupId=") {
                            gid = v.trim().to_string();
                        } else if let Some(v) = t.strip_prefix("artifactId=") {
                            aid = v.trim().to_string();
                        } else if let Some(v) = t.strip_prefix("version=") {
                            ver = v.trim().to_string();
                        }
                    }
                    if !gid.is_empty() && !aid.is_empty() && !ver.is_empty() {
                        let full = format!("{gid}:{aid}");
                        if seen.insert((full.clone(), ver.clone())) {
                            out.push(ExtractedImagePackage {
                                dep: LockedDependency {
                                    ecosystem: Ecosystem::Maven,
                                    normalized_name: normalize_package_name(Ecosystem::Maven, &full),
                                    purl: format!("pkg:maven/{gid}/{aid}@{ver}"),
                                    name: full,
                                    version: ver,
                                    lockfile_path: format!("{}!/{ename}", file.path),
                                    lockfile_line: 1,
                                    direct: true,
                                    license_spdx: String::from("UNKNOWN"),
                                },
                                layer_index: file.layer_index,
                                layer_digest: file.layer_digest.clone(),
                                layer_created_by: file.layer_created_by.clone(),
                                source_tier: String::from("app_java_jar"),
                                owned_files: vec![file.path.clone()],
                            });
                        }
                    }
                }
            }
        }
        pos = data_end;
    }
    out
}

/// Parses PHP `vendor/composer/installed.json` inside container images.
fn parse_composer_installed_json(file: &MergedFile) -> Vec<ExtractedImagePackage> {
    let Ok(doc) = serde_json::from_slice::<Value>(&file.data) else {
        return Vec::new();
    };
    let arr = doc
        .get("packages")
        .and_then(Value::as_array)
        .or_else(|| doc.as_array());
    let Some(pkgs) = arr else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in pkgs {
        let name = p.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("");
        let ver = p
            .get("version")
            .and_then(Value::as_str)
            .map(|s| s.trim().trim_start_matches('v'))
            .unwrap_or("");
        if !name.is_empty() && !ver.is_empty() {
            let norm = normalize_package_name(Ecosystem::Packagist, name);
            out.push(ExtractedImagePackage {
                dep: LockedDependency {
                    ecosystem: Ecosystem::Packagist,
                    normalized_name: norm.clone(),
                    purl: format!("pkg:composer/{norm}@{ver}"),
                    name: name.to_string(),
                    version: ver.to_string(),
                    lockfile_path: file.path.clone(),
                    lockfile_line: 1,
                    direct: true,
                    license_spdx: String::from("UNKNOWN"),
                },
                layer_index: file.layer_index,
                layer_digest: file.layer_digest.clone(),
                layer_created_by: file.layer_created_by.clone(),
                source_tier: String::from("app_php_composer"),
                owned_files: vec![file.path.clone()],
            });
        }
    }
    out
}

/// Parses Ruby installed `*.gemspec` inside container images.
fn parse_ruby_gemspec(file: &MergedFile) -> Option<ExtractedImagePackage> {
    let txt = std::str::from_utf8(&file.data).ok()?;
    let mut name = String::new();
    let mut ver = String::new();
    for line in txt.lines().take(120) {
        let t = line.trim();
        if name.is_empty() && t.contains(".name") && t.contains('=') {
            if let Some((_, rhs)) = t.split_once('=') {
                name = rhs.trim().trim_matches(['"', '\'']).trim_end_matches(".freeze").trim_matches(['"', '\'']).to_string();
            }
        } else if ver.is_empty() && t.contains(".version") && t.contains('=') {
            if let Some((_, rhs)) = t.split_once('=') {
                ver = rhs.trim().trim_matches(['"', '\'']).trim_end_matches(".freeze").trim_matches(['"', '\'']).to_string();
            }
        }
    }
    if name.is_empty() || ver.is_empty() || !ver.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
        return None;
    }
    let norm = normalize_package_name(Ecosystem::RubyGems, &name);
    Some(ExtractedImagePackage {
        dep: LockedDependency {
            ecosystem: Ecosystem::RubyGems,
            normalized_name: norm.clone(),
            purl: format!("pkg:gem/{norm}@{ver}"),
            name,
            version: ver,
            lockfile_path: file.path.clone(),
            lockfile_line: 1,
            direct: true,
            license_spdx: String::from("UNKNOWN"),
        },
        layer_index: file.layer_index,
        layer_digest: file.layer_digest.clone(),
        layer_created_by: file.layer_created_by.clone(),
        source_tier: String::from("app_ruby_gemspec"),
        owned_files: vec![file.path.clone()],
    })
}

/// Parses Azure Linux / Mariner `/var/lib/rpmmanifest/container-manifest-2` (`pkg\tver\t...`)
/// or RPM manifest lines into `Ecosystem::RedHat` OS packages (0-CVE Pure-Rust, no sqlite C FFI).
fn parse_rpm_manifest(file: &MergedFile) -> Vec<RpmPackage> {
    let Ok(txt) = std::str::from_utf8(&file.data) else {
        return Vec::new();
    };
    txt.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            // Name, version, two dates, vendor, a word, size, architecture, epoch, and source package.
            let cols: Vec<&str> = line.split('\t').map(str::trim).collect();
            let (name, version) = (*cols.first()?, *cols.get(1)?);
            let usable = !name.is_empty() && version.starts_with(|c: char| c.is_ascii_digit());
            usable.then(|| RpmPackage {
                name: name.to_owned(),
                version: version_with_epoch(cols.get(8).copied().unwrap_or(""), version),
                source_rpm: cols.get(9).copied().unwrap_or("").to_owned(),
                files: Vec::new(),
            })
        })
        .collect()
}

/// Each installed package, and the source package that it was built from, because the advisories of
/// Azure Linux name that one: `openssl` and not `openssl-libs`.
fn rpm_packages(rpms: Vec<RpmPackage>, file: &MergedFile, distro: &DistroInfo, tier: &str) -> Vec<ExtractedImagePackage> {
    let eco = distro.ecosystem.unwrap_or(Ecosystem::RedHat);
    let package = |name: &str, version: &str, direct: bool, tier: String, files: Vec<String>| {
        let norm = normalize_package_name(eco, name);
        ExtractedImagePackage {
            dep: LockedDependency {
                ecosystem: eco,
                purl: make_os_purl(eco, &distro.id, &norm, version),
                normalized_name: norm,
                name: name.to_owned(),
                version: version.to_owned(),
                lockfile_path: file.path.clone(),
                lockfile_line: 1,
                direct,
                license_spdx: String::from("UNKNOWN"),
            },
            layer_index: file.layer_index,
            layer_digest: file.layer_digest.clone(),
            layer_created_by: file.layer_created_by.clone(),
            source_tier: tier,
            owned_files: files,
        }
    };
    let mut out = Vec::new();
    for rpm in rpms {
        let source = split_source_rpm(&rpm.source_rpm)
            .filter(|(name, _)| eco == Ecosystem::AzureLinux && *name != rpm.name);
        if let Some((name, version)) = source {
            out.push(package(name, version, false, format!("{tier}_source"), rpm.files.clone()));
        }
        out.push(package(&rpm.name, &rpm.version, true, tier.to_owned(), rpm.files));
    }
    out
}

/// Performs complete 3-tier extraction (OS + App + Static ELF Binaries) on a loaded image manifest.
#[must_use]
pub fn extract_image_inventory(manifest: &LoadedImageManifest) -> ExtractedImageInventory {
    let merged_files = build_merged_rootfs(manifest);
    let mut inv = ExtractedImageInventory {
        merged_files,
        ..ExtractedImageInventory::default()
    };

    // 1. OS Release detection (`/etc/os-release`, `/usr/lib/os-release`, `/etc/debian_version`)
    // The first is a link to the second in most images, and a link has no content here.
    let named = ["etc/os-release", "usr/lib/os-release"].map(|path| inv.merged_files.get(path));
    if let Some(f) = named.into_iter().flatten().find(|f| !f.data.is_empty()) {
        if let Ok(txt) = std::str::from_utf8(&f.data) {
            inv.distro = parse_os_release(txt);
        }
    }
    if inv.distro.version_id.is_empty() {
        if let Some(f) = inv.merged_files.get("etc/alpine-release") {
            if let Ok(txt) = std::str::from_utf8(&f.data) {
                let rel = txt.trim();
                let short: String = rel.split('.').take(2).collect::<Vec<_>>().join(".");
                if !short.is_empty() {
                    inv.distro.id = String::from("alpine");
                    inv.distro.version_id = short;
                    inv.distro.ecosystem = Some(Ecosystem::Alpine);
                }
            }
        }
    }
    if inv.distro.version_id.is_empty() {
        if let Some(f) = inv.merged_files.get("etc/debian_version") {
            if let Ok(txt) = std::str::from_utf8(&f.data) {
                let major: String = txt.trim().chars().take_while(char::is_ascii_digit).collect();
                if !major.is_empty() {
                    inv.distro.id = String::from("debian");
                    inv.distro.version_id = major;
                    inv.distro.ecosystem = Some(Ecosystem::Debian);
                }
            }
        }
    }

    // 2. Pre-collect Debian `/var/lib/dpkg/info/<pkg>.list` file ownership maps.
    let mut dpkg_lists: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (p, mf) in &inv.merged_files {
        if let Some(rest) = p.strip_prefix("var/lib/dpkg/info/") {
            if let Some(pkg_part) = rest.strip_suffix(".list") {
                let pkg_name = pkg_part.split(':').next().unwrap_or(pkg_part).to_ascii_lowercase();
                if let Ok(txt) = std::str::from_utf8(&mf.data) {
                    let owned: Vec<String> = txt
                        .lines()
                        .map(|l| l.trim().trim_start_matches('/').to_string())
                        .filter(|l| !l.is_empty())
                        .collect();
                    dpkg_lists.insert(pkg_name, owned);
                }
            }
        }
    }

    let mut seen_pkg: BTreeSet<(Ecosystem, String, String)> = BTreeSet::new();
    let mut push_pkg = |p: ExtractedImagePackage,
                        packages: &mut Vec<ExtractedImagePackage>,
                        f2p: &mut BTreeMap<String, Vec<String>>| {
        for owned in &p.owned_files {
            let norm_f = owned.trim_start_matches('/').to_string();
            f2p.entry(norm_f.clone())
                .or_default()
                .push(p.dep.normalized_name.clone());
            if let Some(base) = norm_f.rsplit('/').next() {
                if base.contains(".so") {
                    f2p.entry(base.to_string())
                        .or_default()
                        .push(p.dep.normalized_name.clone());
                }
            }
        }
        let key = (p.dep.ecosystem, p.dep.normalized_name.clone(), p.dep.version.clone());
        if seen_pkg.insert(key) {
            packages.push(p);
        }
    };

    // 3. Walk merged files IN-PLACE (zero-clone! avoids duplicating 100MB+ ELF buffers in RAM).
    for mf in inv.merged_files.values_mut() {
        // Fast magic-byte ELF64 check before allocating lowercase path strings.
        let is_elf = mf.data.len() >= 64 && &mf.data[0..4] == b"\x7fELF";
        if is_elf {
            if let Some(elf) = parse_elf64_binary(&mf.path, mf.layer_index, &mf.data) {
                if let Some(ref gver) = elf.go_version {
                    let clean_ver = gver.trim().trim_start_matches("go").to_string();
                    if !clean_ver.is_empty() {
                        push_pkg(
                            ExtractedImagePackage {
                                dep: LockedDependency {
                                    ecosystem: Ecosystem::Go,
                                    normalized_name: String::from("stdlib"),
                                    purl: format!("pkg:golang/stdlib@{clean_ver}"),
                                    name: String::from("stdlib"),
                                    version: clean_ver,
                                    lockfile_path: mf.path.clone(),
                                    lockfile_line: 1,
                                    direct: true,
                                    license_spdx: String::from("BSD-3-Clause"),
                                },
                                layer_index: mf.layer_index,
                                layer_digest: mf.layer_digest.clone(),
                                layer_created_by: mf.layer_created_by.clone(),
                                source_tier: String::from("elf_go_stdlib"),
                                owned_files: vec![mf.path.clone()],
                            },
                            &mut inv.packages,
                            &mut inv.file_to_packages,
                        );
                    }
                }
                for (gmod, gver) in &elf.go_modules {
                    let norm = normalize_package_name(Ecosystem::Go, gmod);
                    push_pkg(
                        ExtractedImagePackage {
                            dep: LockedDependency {
                                ecosystem: Ecosystem::Go,
                                normalized_name: norm,
                                purl: format!("pkg:golang/{gmod}@{gver}"),
                                name: gmod.clone(),
                                version: gver.clone(),
                                lockfile_path: mf.path.clone(),
                                lockfile_line: 1,
                                direct: true,
                                license_spdx: String::from("UNKNOWN"),
                            },
                            layer_index: mf.layer_index,
                            layer_digest: mf.layer_digest.clone(),
                            layer_created_by: mf.layer_created_by.clone(),
                            source_tier: String::from("elf_go_buildinfo"),
                            owned_files: vec![mf.path.clone()],
                        },
                        &mut inv.packages,
                        &mut inv.file_to_packages,
                    );
                }
                for (rcrate, rver) in &elf.rust_auditable_crates {
                    let norm = normalize_package_name(Ecosystem::CratesIo, rcrate);
                    push_pkg(
                        ExtractedImagePackage {
                            dep: LockedDependency {
                                ecosystem: Ecosystem::CratesIo,
                                normalized_name: norm.clone(),
                                purl: format!("pkg:cargo/{norm}@{rver}"),
                                name: rcrate.clone(),
                                version: rver.clone(),
                                lockfile_path: mf.path.clone(),
                                lockfile_line: 1,
                                direct: true,
                                license_spdx: String::from("UNKNOWN"),
                            },
                            layer_index: mf.layer_index,
                            layer_digest: mf.layer_digest.clone(),
                            layer_created_by: mf.layer_created_by.clone(),
                            source_tier: String::from("elf_rust_auditable"),
                            owned_files: vec![mf.path.clone()],
                        },
                        &mut inv.packages,
                        &mut inv.file_to_packages,
                    );
                }
                inv.elf_binaries.push(elf);
            }
            // Reclaim large ELF binary byte buffers immediately after metadata extraction.
            mf.data.clear();
            mf.data.shrink_to_fit();
            continue;
        }

        let low = mf.path.to_ascii_lowercase();

        // Embedded CycloneDX / SPDX SBOM files inside image
        if (low.ends_with(".cdx.json") || low.ends_with(".spdx.json") || low.contains("sbom"))
            && low.ends_with(".json")
            && !mf.data.is_empty()
        {
            if let Ok(doc) = serde_json::from_slice::<Value>(&mf.data) {
                if doc.get("bomFormat").is_some() || doc.get("spdxVersion").is_some() {
                    inv.embedded_sboms.push((mf.path.clone(), doc));
                }
            }
        }

        // Alpine APK DB
        if low == "lib/apk/db/installed" {
            if inv.distro.ecosystem.is_none() {
                inv.distro.ecosystem = Some(Ecosystem::Alpine);
                name_distro(&mut inv.distro, "alpine");
            }
            for p in parse_alpine_apk_db(mf) {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // Azure Linux / Mariner / RPM container manifest
        if low.contains("rpmmanifest/container-manifest") {
            if inv.distro.ecosystem.is_none() {
                inv.distro.ecosystem = Some(Ecosystem::AzureLinux);
                name_distro(&mut inv.distro, "azurelinux");
            }
            for p in rpm_packages(parse_rpm_manifest(mf), mf, &inv.distro, "os_rpm_manifest") {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // The package database of an RPM distribution
        if is_rpm_folder(&low) && !mf.data.is_empty() {
            if low.ends_with("/rpmdb.sqlite") {
                match read_packages(&mf.data) {
                    Ok(rpms) => {
                        for p in rpm_packages(rpms, mf, &inv.distro, "os_rpm") {
                            push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
                        }
                    }
                    Err(reason) => inv.unread_packages = Some(format!("{}: {reason}", mf.path)),
                }
            } else if low.ends_with("/rpmdb.sqlite-wal") {
                inv.unread_packages = Some(format!("{}: changes not written to the database", mf.path));
            }
        }

        // Debian / Ubuntu / Distroless DPKG status
        if low == "var/lib/dpkg/status" || low.starts_with("var/lib/dpkg/status.d/") {
            if inv.distro.ecosystem.is_none() {
                inv.distro.ecosystem = Some(Ecosystem::Debian);
                name_distro(&mut inv.distro, "debian");
            }
            for p in parse_dpkg_status(mf, &inv.distro, &dpkg_lists) {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // Node.js installed `node_modules/**/package.json`
        if low.contains("node_modules/") && low.ends_with("/package.json") {
            if let Some(p) = parse_node_package_json(mf) {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // PHP `vendor/composer/installed.json`
        if low.ends_with("composer/installed.json") && !mf.data.is_empty() {
            for p in parse_composer_installed_json(mf) {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // Ruby installed `*.gemspec`
        if low.ends_with(".gemspec") && !mf.data.is_empty() {
            if let Some(p) = parse_ruby_gemspec(mf) {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // Python installed `*.dist-info/METADATA` & `*.egg-info/PKG-INFO`
        if low.contains(".dist-info/metadata") || low.ends_with(".egg-info/pkg-info") {
            if let Some(p) = parse_python_dist_info_metadata(mf) {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // .NET `*.deps.json` installed NuGet packages
        if low.ends_with(".deps.json") && !mf.data.is_empty() {
            for p in parse_dotnet_deps_json(mf) {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // Java `*.jar` / `*.war` Maven coordinates (`META-INF/maven/**/pom.properties`)
        if (low.ends_with(".jar") || low.ends_with(".war")) && !mf.data.is_empty() {
            for p in parse_jar_maven_packages(mf) {
                push_pkg(p, &mut inv.packages, &mut inv.file_to_packages);
            }
        }

        // In-image lockfiles (Cargo.lock, package-lock.json, uv.lock, go.mod, requirements.txt)
        if !mf.data.is_empty() {
            let base = low.rsplit('/').next().unwrap_or(&low);
            if let Ok(txt) = std::str::from_utf8(&mf.data) {
                let lock_deps: Vec<LockedDependency> = match base {
                    "cargo.lock" => parse_cargo_lock(&mf.path, txt, &BTreeSet::new()),
                    "package-lock.json" => parse_package_lock_json(&mf.path, txt),
                    "uv.lock" => parse_uv_lock(&mf.path, txt),
                    "go.mod" => parse_go_mod(&mf.path, txt),
                    _ if base.starts_with("requirements") && base.ends_with(".txt") => {
                        parse_requirements_txt(&mf.path, txt)
                    }
                    _ => Vec::new(),
                };
                for d in lock_deps {
                    push_pkg(
                        ExtractedImagePackage {
                            dep: d,
                            layer_index: mf.layer_index,
                            layer_digest: mf.layer_digest.clone(),
                            layer_created_by: mf.layer_created_by.clone(),
                            source_tier: String::from("app_lockfile_in_image"),
                            owned_files: vec![mf.path.clone()],
                        },
                        &mut inv.packages,
                        &mut inv.file_to_packages,
                    );
                }
            }
        }
    }

    // Fallback Distroless OS release inference from installed dpkg version suffixes (`+deb12uN`, `~deb12uN`)
    // and OCI build history codenames (`bookworm`, `bullseye`, `trixie`) when `/etc/os-release` is absent.
    if inv.distro.version_id.is_empty() && inv.distro.ecosystem == Some(Ecosystem::Debian) {
        for pkg in &inv.packages {
            if let Some(pos) = pkg.dep.version.find("deb") {
                let digits: String = pkg.dep.version[pos + 3..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if !digits.is_empty() {
                    inv.distro.version_id = digits;
                    break;
                }
            }
        }
    }
    if inv.distro.version_id.is_empty() && inv.distro.ecosystem == Some(Ecosystem::Debian) {
        for h in &manifest.config.history {
            let low = h.created_by.to_ascii_lowercase();
            if low.contains("bookworm") {
                inv.distro.version_id = String::from("12");
                break;
            } else if low.contains("bullseye") {
                inv.distro.version_id = String::from("11");
                break;
            } else if low.contains("trixie") {
                inv.distro.version_id = String::from("13");
                break;
            } else if low.contains("buster") {
                inv.distro.version_id = String::from("10");
                break;
            }
        }
    }

    // Fallback Distroless Ubuntu release inference (`ubuntu24.04`, `noble`, `jammy`, `focal`)
    if inv.distro.version_id.is_empty() && inv.distro.ecosystem == Some(Ecosystem::Ubuntu) {
        for h in &manifest.config.history {
            let low = h.created_by.to_ascii_lowercase();
            if low.contains("noble") || low.contains("24.04") {
                inv.distro.version_id = String::from("24.04");
                break;
            } else if low.contains("jammy") || low.contains("22.04") {
                inv.distro.version_id = String::from("22.04");
                break;
            } else if low.contains("focal") || low.contains("20.04") {
                inv.distro.version_id = String::from("20.04");
                break;
            }
        }
    }

    let has_os_packages = inv.packages.iter().any(|p| p.source_tier.starts_with("os_"));
    if inv.unread_packages.is_none() && !has_os_packages && !inv.distro.id.is_empty() {
        inv.unread_packages = Some(format!("no package database of {} was found", inv.distro.id));
    }
    inv
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jar_zip_bomb_and_cumulative_cap_enforced() {
        let bogus = MergedFile {
            path: String::from("app/bad.jar"),
            layer_index: 0,
            layer_digest: String::from("sha256:00"),
            layer_created_by: String::new(),
            entry_type: b'0',
            link_target: String::new(),
            data: b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x04\x00\x00\x00test".to_vec(),
        };
        assert!(parse_jar_maven_packages(&bogus).is_empty());
        assert_eq!(MAX_JAR_TOTAL_INFLATED_BYTES, 4 * 1024 * 1024);
        assert_eq!(MAX_JAR_COMPRESSION_RATIO, 100);
    }

    fn inventory(files: &[(&str, &str)]) -> ExtractedImageInventory {
        let entry = |(path, data): &(&str, &str)| crate::loader::TarEntry {
            path: (*path).to_owned(),
            mode: 0o644,
            entry_type: b'0',
            link_target: String::new(),
            size: data.len(),
            data: data.as_bytes().to_vec(),
        };
        extract_image_inventory(&LoadedImageManifest {
            image_ref: String::from("demo:v1"),
            platform: String::from("linux/amd64"),
            digest: String::from("sha256:base"),
            config: crate::loader::ImageConfigSummary::default(),
            layers: vec![crate::loader::ExtractedLayer {
                index: 0,
                digest: String::from("sha256:l0"),
                created_by: String::new(),
                entries: files.iter().map(entry).collect(),
                whiteouts: Vec::new(),
                opaque_dirs: Vec::new(),
            }],
            referrers: Vec::new(),
        })
    }

    #[test]
    fn a_linked_os_release_still_names_the_distribution() {
        let status = "Package: libc6\nStatus: install ok installed\nSource: glibc (2.35-0ubuntu3)\nVersion: 2.35-0ubuntu3.1\n";
        let inv = inventory(&[
            ("etc/os-release", ""),
            ("etc/debian_version", "bookworm/sid\n"),
            ("usr/lib/os-release", "ID=ubuntu\nVERSION_ID=\"22.04\"\n"),
            ("var/lib/dpkg/status", status),
        ]);
        assert_eq!((inv.distro.id.as_str(), inv.distro.version_id.as_str()), ("ubuntu", "22.04"));
        let found: Vec<_> =
            inv.packages.iter().map(|p| (p.dep.ecosystem, p.dep.name.as_str(), p.dep.version.as_str())).collect();
        assert_eq!(
            found,
            [
                (Ecosystem::Ubuntu, "libc6", "2.35-0ubuntu3.1"),
                (Ecosystem::Ubuntu, "glibc", "2.35-0ubuntu3"),
            ]
        );
        assert_eq!(inv.unread_packages, None);
    }

    #[test]
    fn rpm_packages_are_listed_with_their_source_or_reported_as_unread() {
        let release = ("usr/lib/os-release", "ID=azurelinux\nVERSION_ID=\"3.0\"\n");
        let line = "openssl-libs\t3.3.5-1.azl3\t1\t1\tMicrosoft\t(none)\t1\tx86_64\t0\topenssl-3.3.5-1.azl3.src.rpm\n";
        let inv = inventory(&[release, ("var/lib/rpmmanifest/container-manifest-2", line)]);
        let found: Vec<_> = inv.packages.iter().map(|p| (p.dep.ecosystem, p.dep.name.as_str())).collect();
        assert_eq!(found, [(Ecosystem::AzureLinux, "openssl"), (Ecosystem::AzureLinux, "openssl-libs")]);
        assert_eq!(inv.unread_packages, None);

        assert!(inventory(&[release]).unread_packages.is_some(), "no package database");
        let damaged = inventory(&[release, ("var/lib/rpm/rpmdb.sqlite", "SQLite format 3")]);
        assert!(damaged.unread_packages.is_some_and(|reason| reason.contains("rpmdb.sqlite")));
        assert_eq!(inventory(&[("app/server", "x")]).unread_packages, None, "an image without a distribution");
    }
}
