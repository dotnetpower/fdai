// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust 0-CVE OCI / Docker / ACR Container Image Streaming Loader (`loader.rs`).
//!
//! Supports 4 read-only image sources without any C FFI or external Go binaries:
//! 1. `docker save` tar archives (`.tar` / `.tar.gz`)
//! 2. OCI Image Layout directories (`oci-layout` + `index.json` + `blobs/sha256/...`),
//!    including **multi-architecture OCI Image Index** full-platform traversal
//! 3. Local Docker/Podman daemon read-only export (`docker://<image-ref>`)
//! 4. ACR / OCI Registry v2 Read-Only API (`registry://<registry>/<repo>:<tag|@sha256:...>`)
//!    with Bearer token exchange and OCI Referrers attestation lookup.
//!
//! Security guards (Fail-Closed):
//! - Zip-bomb / gzip-bomb / tar-bomb limits (`MAX_IMAGE_ARCHIVE_BYTES`,
//!   `MAX_LAYER_INFLATED_BYTES`, `MAX_TOTAL_INFLATED_BYTES`, `MAX_COMPRESSION_RATIO`)
//! - Strict tar path normalization & traversal (`..`) rejection
//! - Symlink target escape tracking & non-symlink host file reads.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use analyzer_edb::CoverageLimit;
use serde_json::Value;

use crate::feed::{read_feed, Feed, Item};
use crate::programs::FileFacts;
use crate::unpack::{read_layer, read_tar, Budget};

pub const MAX_IMAGE_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_SINGLE_FILE_BYTES: usize = 160 * 1024 * 1024;
/// Layers are unpacked while they arrive, so these limits are about time and not about memory.
pub const MAX_LAYER_INFLATED_BYTES: u64 = 12 * 1024 * 1024 * 1024;
pub const MAX_TOTAL_INFLATED_BYTES: u64 = 24 * 1024 * 1024 * 1024;
/// Content of files that stays in memory for one image. Programs count only while they are read.
pub const MAX_RETAINED_BYTES: usize = 384 * 1024 * 1024;
/// Packed size of one layer.
const MAX_LAYER_BYTES: u64 = 6 * 1024 * 1024 * 1024;
pub const MAX_COMPRESSION_RATIO: usize = 100;
pub const MAX_TAR_ENTRIES: usize = 600_000;
pub const MAX_LAYERS: usize = 128;
const MAX_PLATFORMS: usize = 8;
const MAX_REFERRERS: usize = 16;
const MAX_SIGNATURE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub struct TarEntry {
    pub path: String,
    pub mode: u32,
    pub entry_type: u8,
    pub link_target: String,
    pub size: usize,
    pub data: Vec<u8>,
    /// What a program or a library says about itself. Its content isn't kept.
    pub facts: Option<Box<FileFacts>>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ImageHistoryItem {
    pub created_by: String,
    pub empty_layer: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ImageConfigSummary {
    pub architecture: String,
    pub os: String,
    pub user: String,
    pub entrypoint: Vec<String>,
    pub cmd: Vec<String>,
    pub env: Vec<String>,
    pub exposed_ports: Vec<String>,
    pub working_dir: String,
    pub has_healthcheck: bool,
    pub labels: BTreeMap<String, String>,
    pub diff_ids: Vec<String>,
    pub history: Vec<ImageHistoryItem>,
}

#[derive(Clone, Debug)]
pub struct ExtractedLayer {
    pub index: usize,
    pub digest: String,
    pub created_by: String,
    pub entries: Vec<TarEntry>,
    pub whiteouts: Vec<String>,
    pub opaque_dirs: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ReferrerArtifact {
    pub digest: String,
    pub artifact_type: String,
    pub media_type: String,
    pub annotations: BTreeMap<String, String>,
    pub payload_json: Option<Value>,
}

#[derive(Clone, Debug, Default)]
pub struct LoadedImageManifest {
    pub image_ref: String,
    pub digest: String,
    pub platform: String,
    pub config: ImageConfigSummary,
    pub layers: Vec<ExtractedLayer>,
    pub referrers: Vec<ReferrerArtifact>,
}

#[derive(Clone, Debug, Default)]
pub struct LoadedImageBundle {
    pub source_kind: String,
    pub target: String,
    /// What a registry returned for the asked name. Empty for a file.
    pub digest: String,
    pub manifests: Vec<LoadedImageManifest>,
    pub coverage_limits: Vec<CoverageLimit>,
}

/// Validates a container image reference string before passing to read-only CLI/HTTP tooling.
#[must_use]
pub fn is_safe_image_ref(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() || t.len() > 256 || t.starts_with('-') {
        return false;
    }
    t.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'/' | b':' | b'.' | b'_' | b'-' | b'@')
    }) && !t.contains("..")
}

/// Normalizes a tar archive path and rejects traversal attempts.
#[must_use]
pub fn normalize_tar_path(raw: &str) -> Option<String> {
    let cleaned = raw.trim().trim_start_matches("./").trim_start_matches('/');
    if cleaned.is_empty() || cleaned.contains('\0') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in cleaned.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// Pure-Rust RFC 1952 gzip decompression with zip-bomb ratio and byte caps.
pub fn gunzip_bounded(data: &[u8], max_out_bytes: usize) -> Result<Vec<u8>, String> {
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 {
        return Err(String::from("not_valid_gzip"));
    }
    let flg = data[3];
    let mut pos = 10_usize;
    // FEXTRA
    if (flg & 0x04) != 0 {
        let len_b = data.get(pos..pos + 2).ok_or_else(|| String::from("gzip_truncated_extra"))?;
        let xlen = usize::from(u16::from_le_bytes([len_b[0], len_b[1]]));
        pos = pos.saturating_add(2).saturating_add(xlen);
    }
    // FNAME
    if (flg & 0x08) != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos = pos.saturating_add(1);
    }
    // FCOMMENT
    if (flg & 0x10) != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos = pos.saturating_add(1);
    }
    // FHCRC
    if (flg & 0x02) != 0 {
        pos = pos.saturating_add(2);
    }
    if pos + 8 > data.len() {
        return Err(String::from("gzip_truncated_header"));
    }
    let deflate_slice = &data[pos..data.len() - 8];
    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(deflate_slice, max_out_bytes)
        .map_err(|e| format!("gzip_inflate_limit_or_corrupt: {e:?}"))?;
    if deflate_slice.len() >= 64
        && out.len() > deflate_slice.len().saturating_mul(MAX_COMPRESSION_RATIO)
    {
        return Err(String::from("gzip_compression_ratio_bomb_rejected"));
    }
    Ok(out)
}

fn maybe_decompress_tar_bytes(raw: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        gunzip_bounded(raw, max_out)
    } else if raw.len() > max_out {
        Err(format!("tar_exceeds_limit_{max_out}"))
    } else {
        Ok(raw.to_vec())
    }
}

pub(crate) fn parse_tar_octal(field: &[u8]) -> u64 {
    // Handle GNU base-256 extension (high bit set), rejecting negative two's-complement values.
    if let Some(&first) = field.first() {
        if (first & 0x80) != 0 {
            if (first & 0x40) != 0 {
                // Negative base-256 value is invalid for file size/mode -> fail-safe 0.
                return 0;
            }
            let mut acc = u64::from(first & 0x7f);
            for &b in field.iter().skip(1) {
                acc = acc.saturating_mul(256) | u64::from(b);
            }
            return acc;
        }
    }
    let s = std::str::from_utf8(field)
        .unwrap_or("")
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if s.is_empty() {
        0
    } else {
        u64::from_str_radix(s, 8).unwrap_or(0)
    }
}

pub(crate) fn trim_tar_str(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).trim().to_string()
}

const MAX_PAX_ENTRIES: usize = 256;
const MAX_PAX_VALUE_BYTES: usize = 4_096;

pub(crate) fn parse_pax_headers(data: &[u8]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let text = String::from_utf8_lossy(data);
    for line in text.lines() {
        if out.len() >= MAX_PAX_ENTRIES {
            break;
        }
        if let Some((_, kv)) = line.split_once(' ') {
            if let Some((k, v)) = kv.split_once('=') {
                if !k.is_empty()
                    && k.len() <= 128
                    && v.len() <= MAX_PAX_VALUE_BYTES
                    && !k.contains('\0')
                    && !v.contains('\0')
                {
                    out.insert(k.to_string(), v.to_string());
                }
            }
        }
    }
    out
}

/// Decides whether a container layer file's bytes should be retained in memory for
/// OS/App/ELF/Secrets/SBOM analysis (prevents RAM blowup on huge media/model assets).
pub(crate) fn should_retain_layer_file_content(path: &str, size: usize) -> bool {
    if size == 0 || size > MAX_SINGLE_FILE_BYTES {
        return false;
    }
    let low = path.to_ascii_lowercase();
    // OS package DBs & ownership lists & distro release
    if low == "etc/os-release"
        || low == "usr/lib/os-release"
        || low == "etc/alpine-release"
        || low == "etc/debian_version"
        || low == "lib/apk/db/installed"
        || low == "var/lib/dpkg/status"
        || low.starts_with("var/lib/dpkg/status.d/")
        || (low.starts_with("var/lib/dpkg/info/") && low.ends_with(".list"))
        || low.starts_with("var/lib/rpm/")
        || low.starts_with("var/lib/rpmmanifest/")
        || low.starts_with("usr/lib/sysimage/rpm/")
        || low.starts_with("etc/cron")
        || low.starts_with("etc/profile.d/")
        || low == "etc/rc.local"
        || low.ends_with(".kube/config")
        || low.ends_with(".aws/credentials")
        || low.ends_with(".azure/accesstokens.json")
        || low == "etc/ld.so.conf"
        || low.starts_with("etc/ld.so.conf.d/")
    {
        return true;
    }
    // App dependency manifests & installed package metadata & SBOM attestations
    if low.ends_with("/package.json")
        || low == "package.json"
        || low.ends_with("package-lock.json")
        || low.ends_with("cargo.lock")
        || low.ends_with("uv.lock")
        || low.ends_with("poetry.lock")
        || low.ends_with("go.mod")
        || low.ends_with("go.sum")
        || low.ends_with("/metadata")
        || low.ends_with(".egg-info/pkg-info")
        || low.ends_with(".deps.json")
        || low.ends_with(".cdx.json")
        || low.ends_with(".spdx.json")
        || low.contains("sbom")
        || low.ends_with("pom.xml")
    {
        return true;
    }
    // Potential secret-bearing text/config/source files (bounded <= 512 KiB)
    if size <= 512 * 1024 {
        let is_text_or_cfg = low.ends_with(".env")
            || low.contains("/.env")
            || low.ends_with(".pem")
            || low.ends_with(".key")
            || low.ends_with(".crt")
            || low.ends_with(".json")
            || low.ends_with(".yaml")
            || low.ends_with(".yml")
            || low.ends_with(".toml")
            || low.ends_with(".ini")
            || low.ends_with(".cfg")
            || low.ends_with(".conf")
            || low.ends_with(".properties")
            || low.ends_with(".sh")
            || low.ends_with(".py")
            || low.ends_with(".js")
            || low.ends_with(".ts")
            || low.ends_with(".mjs")
            || low.ends_with(".cjs")
            || low.ends_with(".rs")
            || low.ends_with(".go")
            || low.ends_with(".java")
            || low.ends_with(".txt")
            || low.contains("id_rsa")
            || low.contains("id_ed25519")
            || low.contains("credentials")
            || low.contains("secret")
            || low.contains("token")
            || low.contains("netrc")
            || low.contains("npmrc")
            || low.contains("pypirc");
        if is_text_or_cfg {
            return true;
        }
    }
    false
}

pub(crate) fn parse_image_config(raw: &[u8]) -> ImageConfigSummary {
    let Ok(doc) = serde_json::from_slice::<Value>(raw) else {
        return ImageConfigSummary::default();
    };
    let cfg = doc.get("config").unwrap_or(&Value::Null);
    let str_vec = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let exposed_ports: Vec<String> = cfg
        .get("ExposedPorts")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let labels: BTreeMap<String, String> = cfg
        .get("Labels")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let diff_ids = str_vec(doc.pointer("/rootfs/diff_ids"));
    let history: Vec<ImageHistoryItem> = doc
        .get("history")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|h| ImageHistoryItem {
                    created_by: h
                        .get("created_by")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    empty_layer: h
                        .get("empty_layer")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();

    ImageConfigSummary {
        architecture: doc
            .get("architecture")
            .and_then(Value::as_str)
            .unwrap_or("amd64")
            .to_string(),
        os: doc
            .get("os")
            .and_then(Value::as_str)
            .unwrap_or("linux")
            .to_string(),
        user: cfg
            .get("User")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string(),
        entrypoint: str_vec(cfg.get("Entrypoint")),
        cmd: str_vec(cfg.get("Cmd")),
        env: str_vec(cfg.get("Env")),
        exposed_ports,
        working_dir: cfg
            .get("WorkingDir")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        has_healthcheck: cfg.get("Healthcheck").is_some_and(|v| !v.is_null()),
        labels,
        diff_ids,
        history,
    }
}

pub(crate) fn non_empty_layer_commands(history: &[ImageHistoryItem]) -> Vec<String> {
    history
        .iter()
        .filter(|h| !h.empty_layer)
        .map(|h| h.created_by.clone())
        .collect()
}

/// Sends a `docker save` archive to the reader.
fn feed_archive<W: Write>(path: &Path, feed: &mut Feed<W>) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("cannot stat image tar {}: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("refused symlink or non-file image tar: {}", path.display()));
    }
    if meta.len() > MAX_IMAGE_ARCHIVE_BYTES {
        return Err(format!("image tar exceeds {MAX_IMAGE_ARCHIVE_BYTES} bytes"));
    }
    let mut file = fs::File::open(path).map_err(|e| format!("cannot read image tar: {e}"))?;
    let label = path.to_string_lossy().into_owned();
    feed.item(&Item::Start { source_kind: String::from("docker_save_tar"), target: label.clone(), digest: String::new() }).map_err(broken_pipe)?;
    feed.item(&Item::Archive { label }).map_err(broken_pipe)?;
    feed.content(&mut file, MAX_IMAGE_ARCHIVE_BYTES).map_err(broken_pipe)?
}

fn broken_pipe(error: std::io::Error) -> String {
    format!("the image reader stopped: {error}")
}

/// Loads a `docker save` tar/tar.gz archive directly from bytes (also used by tests & daemon pipe).
pub fn load_docker_save_tar_bytes(label: &str, raw: &[u8]) -> Result<LoadedImageBundle, String> {
    let mut coverage_limits = Vec::new();
    let outer_bytes = maybe_decompress_tar_bytes(raw, MAX_IMAGE_ARCHIVE_BYTES as usize)?;
    let mut outer_entries = Vec::new();
    read_tar(&mut &outer_bytes[..], 0, true, &mut 0, &mut outer_entries, &mut coverage_limits)
        .map_err(|e| format!("cannot read image tar: {e}"))?;
    let by_path: BTreeMap<String, &TarEntry> = outer_entries
        .iter()
        .map(|e| (e.path.clone(), e))
        .collect();

    let manifest_entry = by_path
        .get("manifest.json")
        .ok_or_else(|| String::from("missing_docker_manifest_json"))?;
    let manifests_json: Vec<Value> = serde_json::from_slice(&manifest_entry.data)
        .map_err(|e| format!("invalid manifest.json: {e}"))?;

    let mut manifests = Vec::new();
    for m in manifests_json {
        let mut budget = Budget::default();
        let cfg_name = m
            .get("Config")
            .and_then(Value::as_str)
            .and_then(normalize_tar_path)
            .unwrap_or_default();
        let cfg_bytes = by_path
            .get(&cfg_name)
            .map(|e| e.data.as_slice())
            .unwrap_or(&[]);
        let config = parse_image_config(cfg_bytes);
        let cmds = non_empty_layer_commands(&config.history);
        let repo_tag = m
            .get("RepoTags")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .unwrap_or(label)
            .to_string();
        let img_digest = format!("sha256:{}", analyzer_sca::osv::sha256_hex_bytes(cfg_bytes));

        let layer_paths: Vec<String> = m
            .get("Layers")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .filter_map(normalize_tar_path)
                    .collect()
            })
            .unwrap_or_default();

        let mut layers = Vec::new();
        for (idx, lp) in layer_paths.iter().take(MAX_LAYERS).enumerate() {
            let Some(le) = by_path.get(lp) else {
                coverage_limits.push(CoverageLimit {
                    code: String::from("image.missing_layer_blob"),
                    detail: format!("layer blob missing in archive: {lp}"),
                });
                continue;
            };
            let diff_id = config
                .diff_ids
                .get(idx)
                .cloned()
                .unwrap_or_else(|| format!("sha256:{}", analyzer_sca::osv::sha256_hex_bytes(&le.data)));
            let cmd = cmds.get(idx).cloned().unwrap_or_default();
            layers.push(read_layer(idx, diff_id, cmd, &le.data[..], &mut budget, &mut coverage_limits));
        }

        let platform = format!("{}/{}", config.os, config.architecture);
        manifests.push(LoadedImageManifest {
            image_ref: repo_tag,
            digest: img_digest,
            platform,
            config,
            layers,
            referrers: Vec::new(),
        });
    }

    Ok(LoadedImageBundle {
        digest: String::new(),
        source_kind: String::from("docker_save_tar"),
        target: label.to_string(),
        manifests,
        coverage_limits,
    })
}

fn open_oci_blob(dir: &Path, digest: &str, max_bytes: u64) -> Result<fs::File, String> {
    if !is_safe_oci_digest(digest) {
        return Err(format!("unsafe_digest:{digest}"));
    }
    let blob_path = dir.join("blobs").join("sha256").join(&digest[7..]);
    let meta = fs::symlink_metadata(&blob_path).map_err(|e| format!("missing_oci_blob:{digest}:{e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > max_bytes {
        return Err(format!("unsafe_or_oversize_oci_blob:{digest}"));
    }
    fs::File::open(&blob_path).map_err(|e| format!("read_oci_blob_failed:{digest}:{e}"))
}

fn read_oci_blob(dir: &Path, digest: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    open_oci_blob(dir, digest, max_bytes)?
        .read_to_end(&mut bytes)
        .map_err(|e| format!("read_oci_blob_failed:{digest}:{e}"))?;
    verify_sha256_digest(digest, &bytes).map(|()| bytes)
}

/// Sends an OCI Image Layout directory (`oci-layout` + `index.json` + `blobs/sha256/...`),
/// recursively walking **all** multi-architecture platform manifests and attached referrer artifacts.
fn feed_oci_layout_dir<W: Write>(dir: &Path, feed: &mut Feed<W>) -> Result<(), String> {
    let meta = fs::symlink_metadata(dir)
        .map_err(|e| format!("cannot stat oci dir {}: {e}", dir.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!("refused symlink or non-dir oci layout: {}", dir.display()));
    }
    let index_path = dir.join("index.json");
    let im = fs::symlink_metadata(&index_path)
        .map_err(|_| String::from("missing_oci_index_json"))?;
    if im.file_type().is_symlink() || !im.is_file() || im.len() > 8 * 1024 * 1024 {
        return Err(String::from("unsafe_oci_index_json"));
    }
    let index_bytes = fs::read(&index_path).map_err(|e| format!("read index.json failed: {e}"))?;
    let index_doc: Value = serde_json::from_slice(&index_bytes)
        .map_err(|e| format!("invalid index.json: {e}"))?;

    let mut referrers: Vec<ReferrerArtifact> = Vec::new();

    let mut manifest_descs: Vec<(String, String)> = Vec::new();
    if let Some(arr) = index_doc.get("manifests").and_then(Value::as_array) {
        for desc in arr {
            let mt = desc.get("mediaType").and_then(Value::as_str).unwrap_or("");
            let dg = desc.get("digest").and_then(Value::as_str).unwrap_or("");
            let artifact_type = desc
                .get("artifactType")
                .and_then(Value::as_str)
                .unwrap_or("");
            if dg.is_empty() {
                continue;
            }
            // Nested OCI Image Index (multi-arch)
            if mt.contains("image.index") || mt.contains("manifest.list") {
                if let Ok(sub_bytes) = read_oci_blob(dir, dg, 8 * 1024 * 1024) {
                    if let Ok(sub_doc) = serde_json::from_slice::<Value>(&sub_bytes) {
                        if let Some(sub_arr) = sub_doc.get("manifests").and_then(Value::as_array) {
                            for sd in sub_arr {
                                let sdg = sd.get("digest").and_then(Value::as_str).unwrap_or("");
                                let plat_os = sd
                                    .pointer("/platform/os")
                                    .and_then(Value::as_str)
                                    .unwrap_or("linux");
                                let plat_arch = sd
                                    .pointer("/platform/architecture")
                                    .and_then(Value::as_str)
                                    .unwrap_or("amd64");
                                // Skip attestation pseudo-manifests as image roots, capture as referrers.
                                if plat_os == "unknown" && plat_arch == "unknown" {
                                    referrers.push(ReferrerArtifact {
                                        digest: sdg.to_string(),
                                        artifact_type: String::from("in-toto-attestation"),
                                        media_type: sd
                                            .get("mediaType")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        annotations: BTreeMap::new(),
                                        payload_json: None,
                                    });
                                } else if !sdg.is_empty() {
                                    manifest_descs.push((
                                        sdg.to_string(),
                                        format!("{plat_os}/{plat_arch}"),
                                    ));
                                }
                            }
                        }
                    }
                }
            } else if !artifact_type.is_empty()
                || mt.contains("cosign")
                || mt.contains("in-toto")
                || mt.contains("spdx")
                || mt.contains("cyclonedx")
                || mt.contains("notary")
            {
                let payload_json = read_oci_blob(dir, dg, 8 * 1024 * 1024)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                referrers.push(ReferrerArtifact {
                    digest: dg.to_string(),
                    artifact_type: artifact_type.to_string(),
                    media_type: mt.to_string(),
                    annotations: BTreeMap::new(),
                    payload_json,
                });
            } else {
                let plat_os = desc
                    .pointer("/platform/os")
                    .and_then(Value::as_str)
                    .unwrap_or("linux");
                let plat_arch = desc
                    .pointer("/platform/architecture")
                    .and_then(Value::as_str)
                    .unwrap_or("amd64");
                manifest_descs.push((dg.to_string(), format!("{plat_os}/{plat_arch}")));
            }
        }
    }

    let target = dir.to_string_lossy().into_owned();
    feed.item(&Item::Start { source_kind: String::from("oci_layout"), target: target.clone(), digest: String::new() }).map_err(broken_pipe)?;
    for (digest, platform) in manifest_descs.into_iter().take(16) {
        let manifest = read_oci_blob(dir, &digest, 8 * 1024 * 1024);
        let manifest = match manifest.and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())) {
            Ok(manifest) => manifest,
            Err(reason) => {
                feed.limit("image.oci_manifest_invalid", reason).map_err(broken_pipe)?;
                continue;
            }
        };
        feed.item(&Item::Image { image_ref: target.clone(), digest, platform, referrers: referrers.clone() }).map_err(broken_pipe)?;
        let mut blobs = |digest: &str, max: u64, out: &mut Feed<W>| match open_oci_blob(dir, digest, max) {
            Ok(mut file) => out.content(&mut file, max),
            Err(reason) => out.content(&mut Missing, max).map(|_| Err(reason)),
        };
        feed_image(&manifest, feed, &mut blobs)?;
    }
    Ok(())
}

/// Content that could not be opened.
struct Missing;

impl Read for Missing {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::NotFound.into())
    }
}

type SendBlob<'a, W> = dyn FnMut(&str, u64, &mut Feed<W>) -> std::io::Result<Result<(), String>> + 'a;

/// Sends the configuration and all layers of one image, in the order in which they lie over each other.
fn feed_image<W: Write>(manifest: &Value, feed: &mut Feed<W>, blob: &mut SendBlob<'_, W>) -> Result<(), String> {
    let digest = |v: &Value| v.get("digest").and_then(Value::as_str).unwrap_or("").to_owned();
    // The reader reports what could not be sent.
    let _ = blob(&digest(&manifest["config"]), 8 * 1024 * 1024, feed).map_err(broken_pipe)?;
    let layers = manifest.get("layers").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    for layer in layers.iter().take(MAX_LAYERS) {
        let digest = digest(layer);
        feed.item(&Item::Layer { digest: digest.clone() }).map_err(broken_pipe)?;
        if let Err(reason) = blob(&digest, MAX_LAYER_BYTES, feed).map_err(broken_pipe)? {
            feed.limit("image.registry_layer_fetch_failed", format!("{digest}: {reason}")).map_err(broken_pipe)?;
        }
    }
    if layers.len() > MAX_LAYERS || layers.is_empty() {
        let detail = format!("{} layers, of which at most {MAX_LAYERS} are read", layers.len());
        feed.limit("image.layers_left_out", detail).map_err(broken_pipe)?;
    }
    Ok(())
}

/// Sends an image from the local Docker daemon via `docker save <ref>`.
fn feed_docker_daemon<W: Write>(image_ref: &str, feed: &mut Feed<W>) -> Result<(), String> {
    let clean = image_ref.trim().trim_start_matches("docker://");
    if !is_safe_image_ref(clean) {
        return Err(format!("invalid_docker_image_ref:{clean}"));
    }
    let mut child = std::process::Command::new("docker")
        .args(["save", "--", clean])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("docker_save_exec_failed:{e}"))?;
    let mut out = child.stdout.take().ok_or("docker_save_exec_failed")?;
    feed.item(&Item::Start { source_kind: String::from("docker_daemon"), target: clean.to_owned(), digest: String::new() }).map_err(broken_pipe)?;
    feed.item(&Item::Archive { label: clean.to_owned() }).map_err(broken_pipe)?;
    let sent = feed.content(&mut out, MAX_IMAGE_ARCHIVE_BYTES).map_err(broken_pipe);
    drop(out);
    let status = child.wait().map_err(|e| format!("docker_save_exec_failed:{e}"))?;
    sent??;
    if status.success() { Ok(()) } else { Err(format!("docker_save_failed:{status}")) }
}

/// Rejects private/loopback/IMDS/CGNAT hosts, octal/decimal/shorthand IPs, and local domains
/// to prevent SSRF when contacting an OCI Registry v2 endpoint.
#[must_use]
pub fn is_safe_registry_host(raw_host: &str) -> bool {
    let host_only = raw_host
        .trim()
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host_only.is_empty()
        || !host_only.contains('.')
        || host_only.starts_with('[')
        || host_only.contains(':')
        || host_only.starts_with("0x")
        || host_only.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    let blocked = [
        "localhost",
        ".localhost",
        ".local",
        ".internal",
        "metadata.google.internal",
        "169.254.",
        "127.",
        "10.",
        "192.168.",
        "0.",
    ];
    if blocked
        .iter()
        .any(|b| host_only == *b || host_only.starts_with(b) || host_only.ends_with(b))
    {
        return false;
    }
    let labels: Vec<&str> = host_only.split('.').collect();
    let all_numeric_like = !labels.is_empty()
        && labels.iter().all(|l| {
            !l.is_empty()
                && (l.bytes().all(|b| b.is_ascii_digit())
                    || l.strip_prefix("0x")
                        .is_some_and(|hx| !hx.is_empty() && hx.bytes().all(|b| b.is_ascii_hexdigit())))
        });
    if all_numeric_like {
        if labels.len() != 4
            || labels
                .iter()
                .any(|l| l.starts_with("0x") || (l.len() > 1 && l.starts_with('0')))
        {
            return false;
        }
        let octets: Option<Vec<u8>> = labels.iter().map(|l| l.parse::<u8>().ok()).collect();
        let Some(oct) = octets else {
            return false;
        };
        if oct[0] == 0
            || oct[0] == 10
            || oct[0] == 127
            || (oct[0] == 100 && (64..=127).contains(&oct[1]))
            || (oct[0] == 169 && oct[1] == 254)
            || (oct[0] == 172 && (16..=31).contains(&oct[1]))
            || (oct[0] == 192 && oct[1] == 168)
            || (oct[0] == 198 && (18..=19).contains(&oct[1]))
            || oct[0] >= 224
        {
            return false;
        }
    }
    true
}

/// Validates an OCI repository path (`[a-z0-9._/-]+`, no traversal or form-injection metacharacters).
#[must_use]
pub fn is_safe_registry_repo(repo: &str) -> bool {
    !repo.is_empty()
        && repo.len() <= 200
        && !repo.contains("..")
        && !repo.starts_with('/')
        && !repo.ends_with('/')
        && repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.'))
}

/// Validates an OCI content digest (`sha256:<64 hex chars>`) before URL path interpolation.
#[must_use]
pub fn is_safe_oci_digest(dg: &str) -> bool {
    let Some((algo, hex)) = dg.split_once(':') else {
        return false;
    };
    algo == "sha256" && hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn constant_time_eq_ascii_hex(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x.to_ascii_lowercase() ^ y.to_ascii_lowercase();
    }
    diff == 0
}

fn parse_registry_ref(raw: &str) -> Result<(String, String, String), String> {
    let clean = raw.trim().trim_start_matches("registry://");
    if !is_safe_image_ref(clean) {
        return Err(format!("invalid_registry_ref:{clean}"));
    }
    let (host, rest) = clean
        .split_once('/')
        .ok_or_else(|| format!("registry_ref_missing_host:{clean}"))?;
    if !is_safe_registry_host(host) {
        return Err(format!("unsafe_registry_host:{host}"));
    }
    let (repo, reference) = if let Some((r, dg)) = rest.split_once('@') {
        if !is_safe_oci_digest(dg) {
            return Err(format!("unsafe_registry_digest:{dg}"));
        }
        // `app:7@sha256:…` is what ran under the tag. The digest decides.
        let name = match r.rsplit_once(':') {
            Some((name, tag)) if !tag.contains('/') => name,
            _ => r,
        };
        (name.to_string(), dg.to_string())
    } else if let Some((r, tag)) = rest.rsplit_once(':') {
        (r.to_string(), tag.to_string())
    } else {
        (rest.to_string(), String::from("latest"))
    };
    if !is_safe_registry_repo(&repo) || reference.is_empty() || reference.contains("..") {
        return Err(format!("invalid_registry_repo_or_tag:{clean}"));
    }
    // The name of Docker Hub is a web page. The registry has another one, and `debian` is `library/debian`.
    if matches!(host.to_ascii_lowercase().as_str(), "docker.io" | "index.docker.io") {
        let repo = if repo.contains('/') { repo } else { format!("library/{repo}") };
        return Ok((String::from("registry-1.docker.io"), repo, reference));
    }
    Ok((host.to_string(), repo, reference))
}

fn verify_sha256_digest(expected_digest: &str, bytes: &[u8]) -> Result<(), String> {
    if !is_safe_oci_digest(expected_digest) {
        return Err(format!("unsafe_digest:{expected_digest}"));
    }
    let (_, hex) = expected_digest.split_once(':').unwrap_or(("", ""));
    let actual = analyzer_sca::osv::sha256_hex_bytes(bytes);
    if !constant_time_eq_ascii_hex(&actual, hex) {
        return Err(format!("sha256_mismatch:{expected_digest}"));
    }
    Ok(())
}

/// `FDAI_REGISTRY_TOKEN` goes only to the registry named in `FDAI_REGISTRY_TOKEN_HOST`. The image
/// reference is user input, so without that name a scan could send the token to any host.
fn configured_registry_token(
    host: &str,
    token: Option<&str>,
    token_host: Option<&str>,
) -> Option<String> {
    let token = token.map(str::trim).filter(|t| !t.is_empty())?;
    let token_host = token_host.map(str::trim).filter(|h| !h.is_empty())?;
    token_host
        .eq_ignore_ascii_case(host)
        .then(|| token.to_string())
}

fn acquire_registry_token(host: &str, repo: &str) -> Option<String> {
    if !is_safe_registry_host(host) || !is_safe_registry_repo(repo) {
        return None;
    }
    if let Some(token) = configured_registry_token(
        host,
        std::env::var("FDAI_REGISTRY_TOKEN").ok().as_deref(),
        std::env::var("FDAI_REGISTRY_TOKEN_HOST").ok().as_deref(),
    ) {
        return Some(token);
    }
    // Azure Container Registry read-only token via logged-in Azure CLI (`az acr login --expose-token`).
    // Never pass tokens on argv (`ps` exposure); pipe form body via stdin (`--data-binary @-`).
    if host.ends_with(".azurecr.io") {
        let reg_name = host.trim_end_matches(".azurecr.io");
        if reg_name.bytes().all(|b| b.is_ascii_alphanumeric()) && !reg_name.is_empty() {
            if let Ok(out) = std::process::Command::new("az")
                .args(["acr", "login", "--name", reg_name, "--expose-token", "-o", "json"])
                .output()
            {
                if out.status.success() {
                    if let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) {
                        if let Some(refresh) = v.get("accessToken").and_then(Value::as_str) {
                            let exchange_url = format!("https://{host}/oauth2/token");
                            let form_body = format!(
                                "grant_type=refresh_token&service={host}&scope=repository:{repo}:pull&refresh_token={refresh}"
                            );
                            if let Ok(mut child) = std::process::Command::new("curl")
                                .args([
                                    "--fail",
                                    "--silent",
                                    "--proto",
                                    "=https",
                                    "--proto-redir",
                                    "=https",
                                    "--max-time",
                                    "20",
                                    "-X",
                                    "POST",
                                    "--data-binary",
                                    "@-",
                                    "--",
                                    &exchange_url,
                                ])
                                .stdin(std::process::Stdio::piped())
                                .stdout(std::process::Stdio::piped())
                                .stderr(std::process::Stdio::null())
                                .spawn()
                            {
                                if let Some(mut stdin) = child.stdin.take() {
                                    use std::io::Write as _;
                                    let _ = stdin.write_all(form_body.as_bytes());
                                }
                                if let Ok(ex) = child.wait_with_output() {
                                    if ex.status.success() {
                                        if let Ok(ev) = serde_json::from_slice::<Value>(&ex.stdout) {
                                            if let Some(at) = ev
                                                .get("access_token")
                                                .or_else(|| ev.get("token"))
                                                .and_then(Value::as_str)
                                            {
                                                return Some(at.to_string());
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Where a registry gives a token to anyone who asks to read a public image: from
/// `www-authenticate: Bearer realm="https://…",service="…"`. The scope is ours and not what the registry
/// wants, so the token can only read this repository.
fn anonymous_token_url(response_head: &str, repo: &str) -> Option<String> {
    let challenge = response_head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim().eq_ignore_ascii_case("www-authenticate").then(|| value.trim())
    })?;
    let (scheme, fields) = challenge.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let field = |name: &str| {
        let value = fields.split_once(&format!("{name}=\""))?.1.split_once('"')?.0;
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'/');
        (!value.is_empty() && value.bytes().all(plain)).then_some(value)
    };
    let realm = field("realm")?;
    let realm_host = realm.strip_prefix("https://")?.split('/').next()?;
    if !is_safe_registry_host(realm_host) {
        return None;
    }
    let service = field("service").map(|s| format!("service={s}&")).unwrap_or_default();
    Some(format!("{realm}?{service}scope=repository:{repo}:pull"))
}

/// Docker Hub, GitHub and others want a token even for a public image. `None` when the registry answers
/// without one, or when it wants a sign-in.
fn anonymous_registry_token(url: &str, accept: &str, repo: &str) -> Option<String> {
    let probe = std::process::Command::new("curl")
        .args(["--silent", "--head", "--proto", "=https", "--max-time", "20", "-H"])
        .arg(format!("Accept: {accept}"))
        .args(["--", url])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let head = String::from_utf8_lossy(&probe.stdout);
    let needs_token = head.lines().next()?.split(' ').nth(1) == Some("401");
    let token_url = needs_token.then(|| anonymous_token_url(&head, repo)).flatten()?;
    let answer = curl_registry_get(&token_url, "application/json", None, 256 * 1024).ok()?;
    let answer: Value = serde_json::from_slice(&answer).ok()?;
    let token = answer.get("token").or_else(|| answer.get("access_token"))?.as_str()?;
    (!token.is_empty()).then(|| token.to_owned())
}

/// Large layers may take long, but not for ever.
const LAYER_SECONDS: u32 = 900;

/// The answer of a registry, read while it arrives.
struct CurlAnswer {
    child: std::process::Child,
    out: std::process::ChildStdout,
    done: bool,
}

impl CurlAnswer {
    fn start(url: &str, accept: &str, token: Option<&str>, max_bytes: u64, seconds: u32) -> Result<Self, String> {
        if accept.chars().any(|c| c == '"' || c.is_control()) {
            return Err(String::from("unsafe_accept_header"));
        }
        // The token goes through stdin (`-K -`), so it never appears in `/proc/<pid>/cmdline`.
        let mut settings = format!("header = \"Accept: {accept}\"\n");
        if let Some(token) = token.filter(|t| !t.chars().any(|c| c == '"' || c.is_control())) {
            settings.push_str(&format!("header = \"Authorization: Bearer {token}\"\n"));
        }
        let mut child = std::process::Command::new("curl")
            .args(["--fail", "--silent", "--show-error", "--location", "--max-redirs", "5"])
            .args(["--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15"])
            .args(["--speed-limit", "1000", "--speed-time", "60", "--max-time", &seconds.to_string()])
            .args(["--max-filesize", &max_bytes.to_string(), "-K", "-", "--", url])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("registry_curl_exec_failed:{e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(settings.as_bytes());
        }
        let out = child.stdout.take().ok_or("registry_curl_exec_failed")?;
        Ok(Self { child, out, done: false })
    }

    /// Whether the whole answer arrived.
    fn finish(&mut self) -> Result<(), String> {
        self.done = true;
        let status = self.child.wait().map_err(|e| format!("registry_curl_wait_failed:{e}"))?;
        let mut reason = String::new();
        if let Some(error) = self.child.stderr.take() {
            let _ = error.take(2_000).read_to_string(&mut reason);
        }
        if status.success() { Ok(()) } else { Err(format!("registry_http_failed:{}", reason.trim())) }
    }
}

impl Read for CurlAnswer {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let read = self.out.read(out)?;
        if read == 0 && !out.is_empty() && !self.done {
            self.finish().map_err(std::io::Error::other)?;
        }
        Ok(read)
    }
}

impl Drop for CurlAnswer {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn curl_registry_get(url: &str, accept: &str, token: Option<&str>, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut answer = CurlAnswer::start(url, accept, token, max_bytes, 60)?;
    let mut body = Vec::new();
    answer.by_ref().take(max_bytes + 1).read_to_end(&mut body).map_err(|e| e.to_string())?;
    if body.len() as u64 > max_bytes {
        return Err(format!("registry_response_exceeds_max_bytes:{max_bytes}"));
    }
    Ok(body)
}

/// What is attached to `subject` in the registry. A signature also gets its content, because a type name
/// alone is not a signature.
fn registry_referrers(host: &str, repo: &str, subject: &str, token: Option<&str>) -> Vec<ReferrerArtifact> {
    let list_url = format!("https://{host}/v2/{repo}/referrers/{subject}");
    let list = curl_registry_get(&list_url, "application/vnd.oci.image.index.v1+json", token, 4 * 1024 * 1024)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let mut referrers = Vec::new();
    for rd in list.iter().filter_map(|l| l.get("manifests")?.as_array()).flatten().take(MAX_REFERRERS) {
        let digest = text(rd, "digest");
        let artifact_type = text(rd, "artifactType");
        let signature = is_safe_oci_digest(&digest)
            && crate::provenance::is_signature_type(&artifact_type.to_ascii_lowercase());
        let payload_json = signature
            .then(|| {
                let url = format!("https://{host}/v2/{repo}/manifests/{digest}");
                let accept = "application/vnd.oci.image.manifest.v1+json";
                let manifest = curl_registry_get(&url, accept, token, MAX_SIGNATURE_BYTES).ok()?;
                verify_sha256_digest(&digest, &manifest).ok()?;
                signature_content(&serde_json::from_slice(&manifest).ok()?, subject, |blob| {
                    let url = format!("https://{host}/v2/{repo}/blobs/{blob}");
                    curl_registry_get(&url, "*/*", token, MAX_SIGNATURE_BYTES).ok()
                })
            })
            .flatten();
        referrers.push(ReferrerArtifact {
            digest,
            artifact_type,
            media_type: text(rd, "mediaType"),
            annotations: BTreeMap::new(),
            payload_json,
        });
    }
    referrers
}

/// The signature that `manifest` holds for `subject`. `None` when it belongs to another image or when its
/// content is missing or changed.
fn signature_content(manifest: &Value, subject: &str, blob: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Value> {
    if manifest.pointer("/subject/digest")?.as_str()? != subject {
        return None;
    }
    let layer = manifest.pointer("/layers/0")?;
    let digest = layer.get("digest")?.as_str().filter(|d| is_safe_oci_digest(d))?;
    let bytes = blob(digest).filter(|b| !b.is_empty() && verify_sha256_digest(digest, b).is_ok())?;
    let content = serde_json::from_slice::<Value>(&bytes).ok();
    if layer.get("mediaType")?.as_str()?.contains("sigstore.bundle") {
        return content.filter(|c| {
            c.get("verificationMaterial").is_some()
                && (c.get("dsseEnvelope").is_some() || c.get("messageSignature").is_some())
        });
    }
    // A Notation signature in COSE format is not JSON; its manifest stands for it.
    Some(content.unwrap_or_else(|| manifest.clone()))
}

const MAX_STATEMENT_BYTES: u64 = 8 * 1024 * 1024;
const ACCEPT_ANY_IMAGE: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";

/// Streams OCI manifests (including multi-arch index), config, layers, and OCI Referrers
/// read-only from Azure Container Registry (`*.azurecr.io/...`) or any OCI Registry v2 endpoint.
fn feed_oci_registry<W: Write>(image_ref: &str, platforms: &[String], feed: &mut Feed<W>) -> Result<(), String> {
    let (host, repo, reference) = parse_registry_ref(image_ref)?;
    let root_url = format!("https://{host}/v2/{repo}/manifests/{reference}");
    let token = acquire_registry_token(&host, &repo)
        .or_else(|| anonymous_registry_token(&root_url, ACCEPT_ANY_IMAGE, &repo));
    let root_bytes = curl_registry_get(&root_url, ACCEPT_ANY_IMAGE, token.as_deref(), 8 * 1024 * 1024)?;
    let root_doc: Value = serde_json::from_slice(&root_bytes)
        .map_err(|e| format!("invalid_registry_manifest:{e}"))?;

    let kind = if host.ends_with(".azurecr.io") { "azure_container_registry" } else { "oci_registry_v2" };
    let digest = format!("sha256:{}", analyzer_sca::osv::sha256_hex_bytes(&root_bytes));
    feed.item(&Item::Start { source_kind: kind.to_owned(), target: image_ref.to_owned(), digest }).map_err(broken_pipe)?;
    let mut targets: Vec<(String, String)> = Vec::new();
    // Build tools put what they know about the build of an image beside it in the same index.
    let mut statements: Vec<(String, String)> = Vec::new();

    if let Some(arr) = root_doc.get("manifests").and_then(Value::as_array) {
        for desc in arr {
            let dg = desc.get("digest").and_then(Value::as_str).unwrap_or("");
            let os = desc.pointer("/platform/os").and_then(Value::as_str).unwrap_or("linux");
            let arch = desc
                .pointer("/platform/architecture")
                .and_then(Value::as_str)
                .unwrap_or("amd64");
            if !dg.is_empty() && !(os == "unknown" && arch == "unknown") {
                targets.push((dg.to_string(), format!("{os}/{arch}")));
            } else if let Some(about) = desc.get("annotations").and_then(|a| a.get("vnd.docker.reference.digest")).and_then(Value::as_str) {
                statements.push((about.to_owned(), dg.to_owned()));
            }
        }
    } else {
        let dg = format!("sha256:{}", analyzer_sca::osv::sha256_hex_bytes(&root_bytes));
        targets.push((dg, String::from("linux/amd64")));
    }

    let index_referrers = if root_doc.get("manifests").is_some() {
        let index_digest = format!("sha256:{}", analyzer_sca::osv::sha256_hex_bytes(&root_bytes));
        registry_referrers(&host, &repo, &index_digest, token.as_deref())
    } else {
        Vec::new()
    };
    // Only what can run here is worth the download, unless nothing fits.
    if targets.iter().any(|(_, platform)| platforms.contains(platform)) {
        targets.retain(|(_, platform)| platforms.contains(platform));
    }
    if targets.len() > MAX_PLATFORMS {
        let left_out: Vec<&str> = targets[MAX_PLATFORMS..].iter().map(|(_, platform)| platform.as_str()).collect();
        let detail = format!("only the first {MAX_PLATFORMS} platforms were checked, not {}", left_out.join(", "));
        feed.limit("image.platforms_left_out", detail).map_err(broken_pipe)?;
    }
    let one_manifest = "application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";
    for (digest, platform) in targets.into_iter().take(MAX_PLATFORMS) {
        let bytes = if root_doc.get("manifests").is_some() {
            let url = format!("https://{host}/v2/{repo}/manifests/{digest}");
            curl_registry_get(&url, one_manifest, token.as_deref(), 8 * 1024 * 1024)
                .and_then(|bytes| verify_sha256_digest(&digest, &bytes).map(|()| bytes))
        } else {
            Ok(root_bytes.clone())
        };
        let manifest = match bytes.and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())) {
            Ok(manifest) => manifest,
            Err(reason) => {
                feed.limit("image.registry_manifest_fetch_failed", reason).map_err(broken_pipe)?;
                continue;
            }
        };
        // Signatures, build provenance and package lists. One on the index covers every platform in it.
        let mut referrers = registry_referrers(&host, &repo, &digest, token.as_deref());
        referrers.extend(index_referrers.iter().cloned());
        let this = digest.clone();
        feed.item(&Item::Image { image_ref: image_ref.to_owned(), digest, platform, referrers }).map_err(broken_pipe)?;
        let mut blobs = |digest: &str, max: u64, out: &mut Feed<W>| {
            if !is_safe_oci_digest(digest) {
                return out.content(&mut Missing, max);
            }
            let url = format!("https://{host}/v2/{repo}/blobs/{digest}");
            match CurlAnswer::start(&url, "*/*", token.as_deref(), max, LAYER_SECONDS) {
                Ok(mut answer) => out.content(&mut answer, max),
                Err(_) => out.content(&mut Missing, max),
            }
        };
        feed_image(&manifest, feed, &mut blobs)?;
        for (_, statement) in statements.iter().filter(|(about, _)| *about == this).take(MAX_REFERRERS) {
            for blob in build_statements(&host, &repo, statement, token.as_deref()) {
                feed.item(&Item::Statement).map_err(broken_pipe)?;
                let _ = blobs(&blob, MAX_STATEMENT_BYTES, feed).map_err(broken_pipe)?;
            }
        }
    }
    Ok(())
}

/// The parts of a build record that say where the source came from. The package list beside them is left
/// out, because the reader finds the packages itself.
fn build_statements(host: &str, repo: &str, digest: &str, token: Option<&str>) -> Vec<String> {
    let read = || -> Option<Value> {
        let url = format!("https://{host}/v2/{repo}/manifests/{digest}");
        let bytes = curl_registry_get(&url, "application/vnd.oci.image.manifest.v1+json", token, 1024 * 1024).ok()?;
        verify_sha256_digest(digest, &bytes).ok()?;
        serde_json::from_slice(&bytes).ok()
    };
    let manifest = is_safe_oci_digest(digest).then(read).flatten().unwrap_or_default();
    let layers = manifest.get("layers").and_then(Value::as_array).into_iter().flatten();
    layers
        .filter(|layer| {
            let kind = layer.get("annotations").and_then(|a| a.get("in-toto.io/predicate-type")).and_then(Value::as_str);
            kind.is_some_and(|kind| kind.contains("provenance"))
        })
        .filter_map(|layer| layer.get("digest")?.as_str().map(str::to_owned))
        .take(4)
        .collect()
}

/// The digest that an image of a registry has now, without reading the image.
pub fn registry_digest(image_ref: &str) -> Result<String, String> {
    let (host, repo, reference) = parse_registry_ref(image_ref)?;
    let url = format!("https://{host}/v2/{repo}/manifests/{reference}");
    let token = acquire_registry_token(&host, &repo).or_else(|| anonymous_registry_token(&url, ACCEPT_ANY_IMAGE, &repo));
    let bytes = curl_registry_get(&url, ACCEPT_ANY_IMAGE, token.as_deref(), 8 * 1024 * 1024)?;
    Ok(format!("sha256:{}", analyzer_sca::osv::sha256_hex_bytes(&bytes)))
}

/// Sends the image `target` to the reader: a folder, an archive, `docker://`, or an image of a registry.
///
/// This side may use the network and credentials, and therefore never unpacks anything.
pub fn feed_container_image(target: &str, platforms: &[String], out: impl Write) -> Result<(), String> {
    let mut feed = Feed::new(BufWriter::with_capacity(1024 * 1024, out));
    let trimmed = target.trim();
    let path = PathBuf::from(trimmed);
    if trimmed.starts_with("docker://") {
        feed_docker_daemon(trimmed, &mut feed)?;
    } else if trimmed.starts_with("registry://") {
        feed_oci_registry(trimmed, platforms, &mut feed)?;
    } else if path.is_dir() {
        feed_oci_layout_dir(&path, &mut feed)?;
    } else if path.is_file() {
        feed_archive(&path, &mut feed)?;
    } else if trimmed.contains('/') && (trimmed.contains(".azurecr.io/") || trimmed.contains(':')) {
        feed_oci_registry(trimmed, platforms, &mut feed)?;
    } else {
        return Err(format!("unsupported_or_missing_image_target:{trimmed}"));
    }
    feed.end().map_err(broken_pipe)
}

/// Loads an image inside this process. The program itself uses the isolated reader instead.
pub fn load_container_image(target: &str) -> Result<LoadedImageBundle, String> {
    let (read, write) = std::io::pipe().map_err(|e| e.to_string())?;
    std::thread::scope(|scope| {
        let sender = scope.spawn(move || feed_container_image(target, &[], write));
        let bundle = read_feed(&mut BufReader::with_capacity(1024 * 1024, read));
        sender.join().map_err(|_| String::from("the image could not be sent"))??;
        bundle
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_token_goes_only_to_its_own_host() {
        let own = Some("registry.example.com");
        assert_eq!(
            configured_registry_token("registry.example.com", Some("t"), own).as_deref(),
            Some("t")
        );
        assert_eq!(
            configured_registry_token("evil.example.net", Some("t"), own),
            None
        );
        assert_eq!(
            configured_registry_token("registry.example.com", Some("t"), None),
            None
        );
        assert_eq!(
            configured_registry_token("registry.example.com", None, own),
            None
        );
    }

    #[test]
    fn docker_hub_has_another_registry_name() {
        let at = |raw: &str| parse_registry_ref(raw).map(|(host, repo, tag)| format!("{host} {repo} {tag}"));
        assert_eq!(at("docker.io/debian:12").as_deref(), Ok("registry-1.docker.io library/debian 12"));
        assert_eq!(at("docker.io/grafana/loki:3").as_deref(), Ok("registry-1.docker.io grafana/loki 3"));
        assert_eq!(at("ghcr.io/org/app:v1").as_deref(), Ok("ghcr.io org/app v1"));
        let digest = format!("sha256:{}", "a".repeat(64));
        assert_eq!(at(&format!("ghcr.io/org/app:v1@{digest}")), Ok(format!("ghcr.io org/app {digest}")));
    }

    #[test]
    fn an_anonymous_token_reads_only_the_image_and_comes_from_a_public_host() {
        let url = |challenge: &str| {
            anonymous_token_url(&format!("HTTP/2 401\r\nWWW-Authenticate: {challenge}\r\n"), "library/debian")
        };
        assert_eq!(
            url(r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="repository:other:push""#)
                .as_deref(),
            Some("https://auth.docker.io/token?service=registry.docker.io&scope=repository:library/debian:pull")
        );
        for refused in [
            r#"Bearer realm="http://auth.docker.io/token""#,
            r#"Bearer realm="https://169.254.169.254/token""#,
            r#"Bearer realm="https://user@localhost/token""#,
            r#"Bearer realm="https://auth.docker.io/token?x=1#""#,
            r#"Basic realm="https://auth.docker.io/token""#,
        ] {
            assert_eq!(url(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_signature_counts_only_with_its_content_and_for_its_image() {
        let digest_of = |b: &[u8]| format!("sha256:{}", analyzer_sca::osv::sha256_hex_bytes(b));
        let image = digest_of(b"image");
        let signed = |media_type: &str, body: &[u8]| {
            serde_json::json!({
                "subject": {"digest": image},
                "layers": [{"mediaType": media_type, "digest": digest_of(body)}],
            })
        };
        let bundle_type = "application/vnd.dev.sigstore.bundle.v0.3+json";
        let bundle: &[u8] = br#"{"verificationMaterial":{},"dsseEnvelope":{}}"#;
        let good = signed(bundle_type, bundle);
        assert!(signature_content(&good, &image, |_| Some(bundle.to_vec())).is_some());
        assert!(signature_content(&good, &digest_of(b"other"), |_| Some(bundle.to_vec())).is_none(), "another image");
        assert!(signature_content(&good, &image, |_| Some(b"changed".to_vec())).is_none(), "changed content");
        assert!(signature_content(&good, &image, |_| None).is_none(), "missing content");
        let empty = signed(bundle_type, b"{}");
        assert!(signature_content(&empty, &image, |_| Some(b"{}".to_vec())).is_none(), "no signature inside");
        let cose = signed("application/cose", b"\xd2\x84");
        assert!(signature_content(&cose, &image, |_| Some(b"\xd2\x84".to_vec())).is_some(), "Notation COSE");
    }

    #[test]
    fn registry_ssrf_and_digest_traversal_blocked() {
        for bad_ref in [
            "registry://169.254.169.254/org/app:latest",
            "registry://127.0.0.1:5000/org/app:latest",
            "registry://localhost./org/app:latest",
            "registry://100.64.0.1/org/app:latest",
            "registry://0177.0.0.1/org/app:latest",
            "registry://myacr.azurecr.io/org/app@../../etc/passwd",
        ] {
            assert!(
                parse_registry_ref(bad_ref).is_err(),
                "must reject unsafe registry ref: {bad_ref}"
            );
        }
        assert!(parse_registry_ref("registry://myacr.azurecr.io/org/app:v1.2").is_ok());
        assert!(!is_safe_oci_digest("../../etc/passwd"));
        assert!(is_safe_oci_digest(&format!("sha256:{}", "a".repeat(64))));
    }
}
