// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Global Release Hub one-line installer (`GET /install`, `GET /install.sh`),
//! Ed25519-signed downloads manifest (`GET /v1/downloads/manifest`, `/v1/downloads/manifest.sig`),
//! exact tuple checksums (`GET /v1/downloads/checksums.txt`), and bounded, symlink-safe
//! Pure-Rust binary distribution (`GET /v1/downloads/{tool}/{target}`).

use crate::hub_downloads_index::{
    artifact_download_filename, render_root_index_response, render_tool_index_response,
    PublishedBinary, DOWNLOADS_INDEX_CSS,
};
use crate::hub_routes::{build_negotiated_response, build_response, etag_matches, json_resp};
use crate::hub_state::{
    canonical_json_bytes, format_unix_rfc3339, now_unix_secs, sha256_hex, ReleaseHubState,
    CANDIDATE_DOCKER_TAGS,
};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::axum::extract::{Path as AxPath, State};
use fdai_http_runtime::axum::http::header::{self, HeaderName, HeaderValue};
use fdai_http_runtime::axum::http::{HeaderMap, Method, StatusCode};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::axum::routing::get;
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::ring::digest::{Context as DigestContext, SHA256};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::UNIX_EPOCH;
use tokio::sync::Semaphore;

pub const DEFAULT_PUBLIC_RELEASE_HUB_URL: &str = "https://hub.msfdai.com";
pub const MAX_DOWNLOAD_ARTIFACT_BYTES: u64 = 256 * 1024 * 1024;
const MANIFEST_TTL_SECS: u64 = 3600;
const MAX_CONCURRENT_DOWNLOADS: usize = 16;
// What names or serves "the current" program is never kept by a cache. A cached list next to a new program
// makes the installer refuse the download, and a cache that fetches a program in parts can mix two of them.
const PUBLIC_DOWNLOAD_MANIFEST_CACHE_CONTROL: &str = "no-cache";
/// `<target>.sha256-<digest>` serves exactly that program or nothing, so every cache may keep it.
const PINNED_DIGEST_MARKER: &str = ".sha256-";
const PUBLIC_IMMUTABLE_ARTIFACT_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
const PUBLIC_STATIC_CSS_CACHE_CONTROL: &str = "public, max-age=3600, stale-while-revalidate=86400";
const DOWNLOAD_STREAM_CHUNK_BYTES: usize = 64 * 1024;

pub const ALLOWED_DOWNLOAD_TOOLS: &[&str] = &[
    "fdai-console-v1",
    "fdai-hub",
    "fdaictl",
    "fdai-log",
    "fdai-log-win",
];

/// Tools visibly listed in the public `/v1/downloads/` directory index.
/// Other `ALLOWED_DOWNLOAD_TOOLS` remain downloadable by direct installer URLs.
pub const PUBLIC_INDEX_DOWNLOAD_TOOLS: &[&str] = &[
    "fdai-log",
    "fdai-log-win",
];

pub const ALLOWED_DOWNLOAD_TARGETS: &[&str] = &[
    "linux-x86_64",
    "linux-aarch64",
    "darwin-aarch64",
    "darwin-x86_64",
    "windows-x86_64",
    "windows-x86_64-zip",
];

#[derive(Clone, Debug)]
struct CachedArtifactDigest {
    size_bytes: u64,
    mtime_nanos: u128,
    sha256: String,
}

static DOWNLOAD_SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();
static ARTIFACT_DIGEST_CACHE: OnceLock<RwLock<BTreeMap<PathBuf, CachedArtifactDigest>>> =
    OnceLock::new();

fn download_semaphore() -> Arc<Semaphore> {
    Arc::clone(DOWNLOAD_SEMAPHORE.get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS))))
}

fn digest_cache() -> &'static RwLock<BTreeMap<PathBuf, CachedArtifactDigest>> {
    ARTIFACT_DIGEST_CACHE.get_or_init(|| RwLock::new(BTreeMap::new()))
}

#[must_use]
pub fn is_loopback_host_header(host: &str) -> bool {
    let trimmed = host.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }
    let bare = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed.split(':').next().unwrap_or("")
    };
    matches!(bare, "127.0.0.1" | "localhost" | "::1")
}

#[must_use]
pub fn sanitize_public_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 256 {
        return String::from(DEFAULT_PUBLIC_RELEASE_HUB_URL);
    }
    let has_valid_scheme = trimmed.starts_with("https://") || trimmed.starts_with("http://");
    if !has_valid_scheme {
        return String::from(DEFAULT_PUBLIC_RELEASE_HUB_URL);
    }
    // Reject shell metacharacters, whitespace, quotes, or control chars (fail-closed).
    let safe_chars = trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'-' | b'_' | b'[' | b']'));
    if !safe_chars {
        return String::from(DEFAULT_PUBLIC_RELEASE_HUB_URL);
    }
    let after_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or("");
    if after_scheme.is_empty() || after_scheme.starts_with('/') || after_scheme.contains("..") {
        return String::from(DEFAULT_PUBLIC_RELEASE_HUB_URL);
    }
    trimmed.to_string()
}

/// Resolve the public Release Hub base URL without allowing unvalidated Host header injection.
/// Host header fallback is accepted ONLY for loopback hosts or hosts explicitly allowlisted in
/// `st.remote_policy.allowed_hosts`.
pub fn resolve_public_base_url(headers: &HeaderMap, st: &ReleaseHubState) -> String {
    if let Ok(env_url) = std::env::var("FDAI_RELEASE_HUB_PUBLIC_URL") {
        let trimmed = env_url.trim();
        if !trimmed.is_empty() {
            return sanitize_public_base_url(trimmed);
        }
    }
    if let Ok(origin) = std::env::var("FDAI_RELEASE_HUB_REMOTE_ORIGIN") {
        let trimmed = origin.trim();
        if !trimmed.is_empty() {
            return sanitize_public_base_url(trimmed);
        }
    }
    if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        let host = host.trim();
        if is_loopback_host_header(host) {
            return sanitize_public_base_url(&format!("http://{host}"));
        }
        let bare = host.split(':').next().unwrap_or("").to_ascii_lowercase();
        if !bare.is_empty() && st.remote_policy.allowed_hosts.contains(&bare) {
            return sanitize_public_base_url(&format!("https://{host}"));
        }
    }
    String::from(DEFAULT_PUBLIC_RELEASE_HUB_URL)
}

pub fn validate_download_slugs(
    tool: &str,
    target: &str,
) -> Result<(&'static str, &'static str), &'static str> {
    let valid_tool = ALLOWED_DOWNLOAD_TOOLS
        .iter()
        .copied()
        .find(|&allowed| allowed == tool)
        .ok_or("unsupported_download_tool")?;
    let valid_target = ALLOWED_DOWNLOAD_TARGETS
        .iter()
        .copied()
        .find(|&allowed| allowed == target)
        .ok_or("unsupported_download_target")?;
    Ok((valid_tool, valid_target))
}

fn is_valid_artifact_version(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.len() < 3 || trimmed.len() > 32 || !trimmed.contains('.') || trimmed.contains("..") {
        return false;
    }
    let bytes = trimmed.as_bytes();
    if !bytes[0].is_ascii_digit() || !bytes[bytes.len() - 1].is_ascii_alphanumeric() {
        return false;
    }
    bytes.iter().all(|b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-')
    })
}

fn resolve_tool_version(bin_dir: &Path, tool: &str) -> Option<String> {
    let base = fs::canonicalize(bin_dir).ok()?;
    let ver_file = base.join(format!("{tool}.version"));
    let lmeta = fs::symlink_metadata(&ver_file).ok()?;
    if lmeta.file_type().is_symlink() || !lmeta.is_file() || lmeta.len() > 64 {
        return None;
    }
    let canonical = fs::canonicalize(&ver_file).ok()?;
    if !canonical.starts_with(&base) {
        return None;
    }
    let content = fs::read_to_string(&canonical).ok()?;
    let trimmed = content.trim();
    if is_valid_artifact_version(trimmed) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub(crate) fn compare_artifact_versions(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (a_core, a_pre) = a.split_once('-').map_or((a, None), |(c, p)| (c, Some(p)));
    let (b_core, b_pre) = b.split_once('-').map_or((b, None), |(c, p)| (c, Some(p)));
    let mut a_parts = a_core.split('.');
    let mut b_parts = b_core.split('.');
    loop {
        match (a_parts.next(), b_parts.next()) {
            (Some(ap), Some(bp)) => {
                let ord = match (ap.parse::<u64>(), bp.parse::<u64>()) {
                    (Ok(an), Ok(bn)) => an.cmp(&bn),
                    _ => ap.cmp(bp),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => break,
        }
    }
    match (a_pre, b_pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(ap), Some(bp)) => ap.cmp(bp),
    }
}

fn parse_versioned_artifact_filename(tool: &str, filename: &str) -> Option<(&'static str, String)> {
    let prefix = format!("{tool}-");
    let rest = filename.strip_prefix(&prefix)?;
    for &target in ALLOWED_DOWNLOAD_TARGETS {
        let suffix = if let Some(base_target) = target.strip_suffix("-zip") {
            format!("-{base_target}.zip")
        } else if target.starts_with("windows-") {
            format!("-{target}.exe")
        } else {
            format!("-{target}")
        };
        if let Some(ver) = rest.strip_suffix(&suffix) {
            if is_valid_artifact_version(ver)
                && artifact_download_filename(tool, target, Some(ver)) == filename
            {
                return Some((target, ver.to_string()));
            }
        }
    }
    None
}

fn validate_artifact_candidate(base: &Path, candidate: &Path) -> Option<(PathBuf, u64, u128)> {
    // Explicitly reject symlinks before canonicalization (fail-closed against symlink escapes).
    let lmeta = fs::symlink_metadata(candidate).ok()?;
    if lmeta.file_type().is_symlink() || !lmeta.is_file() {
        return None;
    }
    let size = lmeta.len();
    if size == 0 || size > MAX_DOWNLOAD_ARTIFACT_BYTES {
        return None;
    }
    let canonical = fs::canonicalize(candidate).ok()?;
    if !canonical.starts_with(base) {
        return None;
    }
    let mtime_nanos = lmeta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((canonical, size, mtime_nanos))
}

fn discover_versioned_artifacts(
    base: &Path,
    tool: &str,
) -> Vec<(&'static str, String, PathBuf, u64, u128)> {
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Ok(fname) = entry.file_name().into_string() else {
            continue;
        };
        let Some((target, ver)) = parse_versioned_artifact_filename(tool, &fname) else {
            continue;
        };
        if let Some((canonical, size, mtime_nanos)) =
            validate_artifact_candidate(base, &entry.path())
        {
            found.push((target, ver, canonical, size, mtime_nanos));
        }
    }
    found.sort_by(|a, b| {
        compare_artifact_versions(&b.1, &a.1)
            .then_with(|| a.0.cmp(b.0))
    });
    found
}

fn resolve_target_from_slug_or_filename(
    bin_dir: Option<&Path>,
    valid_tool: &'static str,
    target_or_filename: &str,
) -> Result<(&'static str, Option<String>, bool), &'static str> {
    let tool_version = bin_dir.and_then(|dir| resolve_tool_version(dir, valid_tool));
    if let Some(&exact_target) = ALLOWED_DOWNLOAD_TARGETS
        .iter()
        .find(|&&allowed| allowed == target_or_filename)
    {
        return Ok((exact_target, tool_version, false));
    }
    if let Some((target, ver)) = parse_versioned_artifact_filename(valid_tool, target_or_filename) {
        return Ok((target, Some(ver), true));
    }
    for &candidate_target in ALLOWED_DOWNLOAD_TARGETS {
        if artifact_download_filename(valid_tool, candidate_target, None) == target_or_filename {
            return Ok((candidate_target, tool_version, false));
        }
    }
    Err("unsupported_download_target")
}

fn legacy_artifact_candidates(base: &Path, tool: &str, target: &str) -> Vec<PathBuf> {
    if let Some(base_target) = target.strip_suffix("-zip") {
        vec![
            base.join(format!("{tool}-{base_target}.zip")),
            base.join(format!("{tool}-{target}.zip")),
            base.join(format!("{tool}-{target}")),
        ]
    } else if target.starts_with("windows-") {
        vec![
            base.join(format!("{tool}-{target}.exe")),
            base.join(format!("{tool}-{target}")),
        ]
    } else {
        vec![base.join(format!("{tool}-{target}"))]
    }
}

fn resolve_artifact_file_for_version(
    bin_dir: &Path,
    tool: &str,
    target: &str,
    requested_version: Option<&str>,
    explicit_version: bool,
) -> Option<(PathBuf, u64, u128, Option<String>)> {
    let base = fs::canonicalize(bin_dir).ok()?;
    let latest_version = resolve_tool_version(&base, tool);

    if explicit_version {
        let ver = requested_version?;
        let versioned = base.join(artifact_download_filename(tool, target, Some(ver)));
        if let Some((canonical, size, mtime_nanos)) = validate_artifact_candidate(&base, &versioned)
        {
            return Some((canonical, size, mtime_nanos, Some(ver.to_string())));
        }
        // Only fall back to an unversioned legacy file when the caller asked for the current
        // `{tool}.version` (e.g. `fdai-log-0.1.0-linux-x86_64` backed by `fdai-log-linux-x86_64`).
        if latest_version.as_deref() == Some(ver) {
            for legacy in legacy_artifact_candidates(&base, tool, target) {
                if let Some((canonical, size, mtime_nanos)) =
                    validate_artifact_candidate(&base, &legacy)
                {
                    return Some((canonical, size, mtime_nanos, Some(ver.to_string())));
                }
            }
        }
        return None;
    }

    let preferred = requested_version.or(latest_version.as_deref());
    if let Some(ver) = preferred {
        let versioned = base.join(artifact_download_filename(tool, target, Some(ver)));
        if let Some((canonical, size, mtime_nanos)) = validate_artifact_candidate(&base, &versioned)
        {
            return Some((canonical, size, mtime_nanos, Some(ver.to_string())));
        }
    }

    // If `{tool}.version` wasn't matched directly, pick the highest semver versioned file on disk.
    if let Some((_, ver, canonical, size, mtime_nanos)) = discover_versioned_artifacts(&base, tool)
        .into_iter()
        .find(|(t, _, _, _, _)| *t == target)
    {
        return Some((canonical, size, mtime_nanos, Some(ver)));
    }

    for legacy in legacy_artifact_candidates(&base, tool, target) {
        if let Some((canonical, size, mtime_nanos)) = validate_artifact_candidate(&base, &legacy) {
            return Some((canonical, size, mtime_nanos, preferred.map(String::from)));
        }
    }
    None
}

fn stream_sha256_file(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut ctx = DigestContext::new(&SHA256);
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_DOWNLOAD_ARTIFACT_BYTES {
            return None;
        }
        ctx.update(&buf[..n]);
    }
    let digest = ctx.finish();
    let mut out = String::with_capacity(64);
    for b in digest.as_ref() {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
    }
    Some(out)
}

async fn cached_artifact_meta(path: PathBuf, size: u64, mtime_nanos: u128) -> Option<(String, u64)> {
    if let Ok(guard) = digest_cache().read() {
        if let Some(entry) = guard.get(&path) {
            if entry.size_bytes == size && entry.mtime_nanos == mtime_nanos {
                return Some((entry.sha256.clone(), entry.size_bytes));
            }
        }
    }
    let path_for_hash = path.clone();
    let sha = tokio::task::spawn_blocking(move || stream_sha256_file(&path_for_hash))
        .await
        .ok()
        .flatten()?;
    if let Ok(mut guard) = digest_cache().write() {
        if guard.len() > 128 {
            guard.clear();
        }
        guard.insert(
            path,
            CachedArtifactDigest {
                size_bytes: size,
                mtime_nanos,
                sha256: sha.clone(),
            },
        );
    }
    Some((sha, size))
}

fn sign_payload(st: &ReleaseHubState, canonical: &[u8]) -> String {
    st.sign_bytes_b64(canonical)
}

#[must_use]
pub fn render_posix_install_script(base_url: &str, release_version: &str, channel: &str) -> String {
    let hub = sanitize_public_base_url(base_url);
    let ver = if release_version
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        && !release_version.is_empty()
    {
        release_version
    } else {
        "latest"
    };
    let ch = if matches!(channel, "RELEASE" | "RELEASE_CANDIDATE" | "DEV") {
        channel
    } else {
        "RELEASE"
    };
    format!(
        r#"#!/usr/bin/env sh
# FDAI Pure-Rust one-line installer (served by global Release Hub).
# Supports two user paths:
#   1. Direct Console Web: fdai-console-v1 --host 127.0.0.1 --port 5290
#   2. Lifecycle Hub Bootstrap: fdai-hub start --release-hub {hub}
#
# Usage:
#   curl -fsSL {hub}/install | sh
#   curl -fsSL {hub}/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"

set -eu
umask 077

HUB_URL="{hub}"
CHANNEL="{ch}"
RELEASE_VERSION="{ver}"
INSTALL_DIR="${{FDAI_INSTALL_DIR:-$HOME/.local/bin}}"
REQUESTED_TOOL="all"
PUBLIC_KEY_PEM=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --tool) REQUESTED_TOOL="$2"; shift 2 ;;
    --dir) INSTALL_DIR="$2"; shift 2 ;;
    --channel) CHANNEL="$2"; shift 2 ;;
    --public-key) PUBLIC_KEY_PEM="$2"; shift 2 ;;
    --hub-url)
      case "$2" in
        https://*) HUB_URL="${{2%/}}" ;;
        http://127.0.0.1*|http://localhost*|http://\[::1\]*) HUB_URL="${{2%/}}" ;;
        *) echo "Non-loopback --hub-url must use https:// (got: $2)" >&2; exit 2 ;;
      esac
      shift 2
      ;;
    -h|--help)
      echo "Usage: install.sh [--tool all|fdai-console-v1|fdai-hub|fdaictl|fdai-log] [--dir <path>] [--channel RELEASE|RELEASE_CANDIDATE|DEV] [--public-key <ed25519.pem>]"
      exit 0
      ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

if ! command -v curl >/dev/null 2>&1; then
  echo "[fdai-install] ERROR: curl is required." >&2
  exit 1
fi

curl_fetch() {{
  case "$HUB_URL" in
    https://*) curl --proto '=https' --tlsv1.2 -fsSL "$@" ;;
    *) curl -fsSL "$@" ;;
  esac
}}

OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"
case "$OS" in
  linux) OS_SLUG="linux" ;;
  darwin) OS_SLUG="darwin" ;;
  *) echo "Unsupported OS: $OS" >&2; exit 1 ;;
esac
case "$ARCH" in
  x86_64|amd64) ARCH_SLUG="x86_64" ;;
  aarch64|arm64) ARCH_SLUG="aarch64" ;;
  *) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
TARGET="${{OS_SLUG}}-${{ARCH_SLUG}}"

case "$REQUESTED_TOOL" in
  all) TOOLS="fdai-console-v1 fdai-hub fdaictl fdai-log" ;;
  fdai-console-v1|fdai-hub|fdaictl|fdai-log) TOOLS="$REQUESTED_TOOL" ;;
  console) TOOLS="fdai-console-v1" ;;
  hub) TOOLS="fdai-hub" ;;
  cli) TOOLS="fdaictl" ;;
  log) TOOLS="fdai-log" ;;
  *) echo "Unsupported --tool: $REQUESTED_TOOL" >&2; exit 2 ;;
esac

mkdir -p "$INSTALL_DIR"
TMP_DIR="$(mktemp -d)"
STAGED_TMP=""
cleanup_install() {{
  rm -rf "$TMP_DIR"
  if [ -n "$STAGED_TMP" ] && [ -f "$STAGED_TMP" ]; then
    rm -f "$STAGED_TMP"
  fi
}}
trap cleanup_install EXIT

CHECKSUMS_TXT="$TMP_DIR/checksums.txt"
MANIFEST_SIG="$TMP_DIR/manifest.sig"
fetch_checksums() {{
  echo "[fdai-install] Fetching signed checksums from ${{HUB_URL}}/v1/downloads/checksums.txt (channel=${{CHANNEL}}, version=${{RELEASE_VERSION}})..."
  curl_fetch "${{HUB_URL}}/v1/downloads/checksums.txt" -o "$CHECKSUMS_TXT"

  if [ -n "$PUBLIC_KEY_PEM" ]; then
    if ! command -v openssl >/dev/null 2>&1; then
      echo "[fdai-install] ERROR: openssl is required to verify --public-key Ed25519 signature." >&2
      exit 1
    fi
    curl_fetch "${{HUB_URL}}/v1/downloads/manifest.sig" -o "$MANIFEST_SIG"
    awk '$1=="sig_b64:" {{print $2}}' "$MANIFEST_SIG" | openssl base64 -d -A > "$TMP_DIR/sig.bin"
    awk '$1=="canonical_b64:" {{print $2}}' "$MANIFEST_SIG" | openssl base64 -d -A > "$TMP_DIR/canonical.json"
    if ! openssl pkeyutl -verify -pubin -inkey "$PUBLIC_KEY_PEM" -rawin -in "$TMP_DIR/canonical.json" -sigfile "$TMP_DIR/sig.bin" >/dev/null 2>&1; then
      echo "[fdai-install] ERROR: Ed25519 signature verification failed for ${{HUB_URL}}/v1/downloads/manifest.sig" >&2
      exit 1
    fi
    echo "[fdai-install] Verified Ed25519 Release Hub manifest signature."
  fi
}}
fetch_checksums

verify_sha256() {{
  file_path="$1"
  expected="$2"
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "$file_path" | awk '{{print $1}}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "$file_path" | awk '{{print $1}}')"
  else
    echo "[fdai-install] ERROR: sha256sum or shasum is required for integrity verification." >&2
    exit 1
  fi
  if [ "$actual" != "$expected" ]; then
    echo "[fdai-install] ERROR: SHA-256 mismatch for $file_path (expected=$expected actual=$actual)" >&2
    exit 1
  fi
}}

INSTALLED=""
SKIPPED=""
for tool in $TOOLS; do
  artifact="${{tool}}-${{TARGET}}"
  out="$TMP_DIR/${{tool}}"
  hdr="$TMP_DIR/${{tool}}.headers"
  attempt=1
  while :; do
    manifest_sha="$(awk -v a="$artifact" '$2 == a {{print $1; exit}}' "$CHECKSUMS_TXT")"
    if [ -z "$manifest_sha" ] && [ "$REQUESTED_TOOL" = "all" ]; then
      SKIPPED="$SKIPPED ${{tool}}"
      continue 2
    fi
    if [ -z "$manifest_sha" ]; then
      echo "[fdai-install] ERROR: Prebuilt binary ${{artifact}} is not yet published on ${{HUB_URL}} (/v1/downloads/checksums.txt)." >&2
      echo "[fdai-install] Run from source instead:" >&2
      echo "  git clone https://github.com/dotnetpower/fdai.git && cd fdai && make lifecycle-hub-up" >&2
      exit 1
    fi
    # The address holds the checksum, so it can only return the program of this list.
    url="${{HUB_URL}}/v1/downloads/${{tool}}/${{TARGET}}.sha256-${{manifest_sha}}"
    echo "[fdai-install] Downloading ${{artifact}}..."
    if curl_fetch -D "$hdr" "$url" -o "$out"; then break; fi
    if [ "$attempt" -ge 6 ]; then
      echo "[fdai-install] ERROR: Binary ${{artifact}} failed to download from ${{HUB_URL}}." >&2
      exit 1
    fi
    echo "[fdai-install] The download did not work. A new version may be going live. Trying again in ${{FDAI_INSTALL_RETRY_SECS:-10}} seconds (${{attempt}} of 5)..." >&2
    sleep "${{FDAI_INSTALL_RETRY_SECS:-10}}"
    attempt=$((attempt + 1))
    fetch_checksums
  done
  header_sha="$(awk 'tolower($1)=="x-fdai-sha256:" {{gsub("\r",""); print $2}}' "$hdr" | head -n 1)"
  if [ -z "$header_sha" ]; then
    echo "[fdai-install] ERROR: Missing X-FDAI-SHA256 verification header from Release Hub." >&2
    exit 1
  fi
  if [ "$header_sha" != "$manifest_sha" ]; then
    echo "[fdai-install] ERROR: Header SHA-256 (${{header_sha}}) disagrees with checksums.txt entry for ${{artifact}} (${{manifest_sha}})." >&2
    exit 1
  fi
  verify_sha256 "$out" "$manifest_sha"
  STAGED_TMP="${{INSTALL_DIR}}/.${{tool}}.tmp.$$"
  cp "$out" "$STAGED_TMP"
  chmod 0755 "$STAGED_TMP"
  mv -f "$STAGED_TMP" "${{INSTALL_DIR}}/${{tool}}"
  STAGED_TMP=""
  echo "[fdai-install] Verified and installed ${{INSTALL_DIR}}/${{tool}} (sha256=${{manifest_sha}})"
  INSTALLED="$INSTALLED ${{tool}}"
done

if [ -z "$INSTALLED" ]; then
  echo "[fdai-install] ERROR: ${{HUB_URL}} has no programs for ${{TARGET}}." >&2
  exit 1
fi

echo ""
echo "[fdai-install] Done. Installed in ${{INSTALL_DIR}}:${{INSTALLED}}"
if [ -n "$SKIPPED" ]; then
  echo "[fdai-install] Not offered here for ${{TARGET}}, so left out:${{SKIPPED}}"
fi
echo "[fdai-install] Ensure ${{INSTALL_DIR}} is on your PATH."
case "$INSTALLED " in
  *" fdai-hub "*) echo "  Install or update FDAI on Azure: fdai-hub start --release-hub ${{HUB_URL}}" ;;
esac
case "$INSTALLED " in
  *" fdai-console-v1 "*) echo "  Try the Console on this computer: fdai-console-v1 --host 127.0.0.1 --port 5290" ;;
esac
"#
    )
}

fn latest_release_info(st: &ReleaseHubState) -> (String, String) {
    let Ok(guard) = st.data.read() else {
        return (String::from("0.1.0"), String::from("RELEASE"));
    };
    if let Some(rel_id) = guard.channel_memberships.get("RELEASE").and_then(|v| v.last()) {
        if let Some(rel) = guard.releases.get(rel_id) {
            if rel.recalled_at.is_none() {
                return (rel.id.clone(), String::from("RELEASE"));
            }
        }
    }
    if let Some(rel) = guard
        .releases
        .values()
        .filter(|r| r.recalled_at.is_none())
        .max_by(|a, b| a.published_at.cmp(&b.published_at))
    {
        return (rel.id.clone(), String::from("RELEASE"));
    }
    (String::from("0.1.0"), String::from("RELEASE"))
}

fn configured_bin_dir() -> Option<PathBuf> {
    std::env::var("FDAI_RELEASE_HUB_BIN_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

async fn collect_published_binaries_from(
    bin_dir: Option<&Path>,
) -> Vec<PublishedBinary> {
    let mut rows = Vec::new();
    let canonical_base = bin_dir.and_then(|dir| fs::canonicalize(dir).ok());
    for &tool in ALLOWED_DOWNLOAD_TOOLS {
        let mut seen_targets: std::collections::BTreeSet<&'static str> =
            std::collections::BTreeSet::new();
        if let Some(ref base) = canonical_base {
            for (target, ver, path, size, mtime_nanos) in discover_versioned_artifacts(base, tool) {
                seen_targets.insert(target);
                let Some((sha, sz)) = cached_artifact_meta(path, size, mtime_nanos).await else {
                    continue;
                };
                rows.push(PublishedBinary {
                    tool: tool.to_string(),
                    target: target.to_string(),
                    version: Some(ver),
                    sha256: Some(sha),
                    size_bytes: Some(sz),
                    mtime_secs: Some((mtime_nanos / 1_000_000_000) as u64),
                });
            }
        }
        let fallback_version = canonical_base
            .as_deref()
            .and_then(|dir| resolve_tool_version(dir, tool));
        for &target in ALLOWED_DOWNLOAD_TARGETS {
            if seen_targets.contains(target) {
                continue;
            }
            let resolved = if let Some(ref base) = canonical_base {
                let legacy = legacy_artifact_candidates(base, tool, target)
                    .into_iter()
                    .find_map(|p| validate_artifact_candidate(base, &p));
                if let Some((path, size, mtime_nanos)) = legacy {
                    cached_artifact_meta(path, size, mtime_nanos)
                        .await
                        .map(|(sha, sz)| (sha, sz, (mtime_nanos / 1_000_000_000) as u64))
                } else {
                    None
                }
            } else {
                None
            };
            if target.ends_with("-zip") && resolved.is_none() {
                continue;
            }
            let (sha256, size_bytes, mtime_secs) = match resolved {
                Some((sha, sz, mtime)) => (Some(sha), Some(sz), Some(mtime)),
                None => (None, None, None),
            };
            rows.push(PublishedBinary {
                tool: tool.to_string(),
                target: target.to_string(),
                version: fallback_version.clone(),
                sha256,
                size_bytes,
                mtime_secs,
            });
        }
    }
    rows
}

async fn collect_latest_binaries_from(
    bin_dir: Option<&Path>,
) -> Vec<PublishedBinary> {
    let mut rows = Vec::new();
    for &tool in ALLOWED_DOWNLOAD_TOOLS {
        let fallback_version = bin_dir.and_then(|dir| resolve_tool_version(dir, tool));
        for &target in ALLOWED_DOWNLOAD_TARGETS {
            let resolved = if let Some(dir) = bin_dir {
                if let Some((path, size, mtime_nanos, ver)) = resolve_artifact_file_for_version(
                    dir,
                    tool,
                    target,
                    fallback_version.as_deref(),
                    false,
                ) {
                    cached_artifact_meta(path, size, mtime_nanos)
                        .await
                        .map(|(sha, sz)| (sha, sz, (mtime_nanos / 1_000_000_000) as u64, ver))
                } else {
                    None
                }
            } else {
                None
            };
            if target.ends_with("-zip") && resolved.is_none() {
                continue;
            }
            let (sha256, size_bytes, mtime_secs, version) = match resolved {
                Some((sha, sz, mtime, ver)) => (Some(sha), Some(sz), Some(mtime), ver),
                None => (None, None, None, fallback_version.clone()),
            };
            rows.push(PublishedBinary {
                tool: tool.to_string(),
                target: target.to_string(),
                version,
                sha256,
                size_bytes,
                mtime_secs,
            });
        }
    }
    rows
}

async fn collect_published_binaries(base_url: &str) -> Vec<PublishedBinary> {
    let _ = base_url;
    let bin_dir = configured_bin_dir();
    collect_published_binaries_from(bin_dir.as_deref()).await
}

async fn collect_latest_binaries(base_url: &str) -> Vec<PublishedBinary> {
    let _ = base_url;
    let bin_dir = configured_bin_dir();
    collect_latest_binaries_from(bin_dir.as_deref()).await
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManifestCacheKey {
    key_id: String,
    base_url: String,
    version: String,
    channel: String,
    dir_fingerprint: String,
    time_bucket: u64,
}

#[derive(Clone, Debug)]
struct CachedDownloadManifest {
    key: ManifestCacheKey,
    signed: Value,
    canonical: Vec<u8>,
    sig_b64: String,
    checksums: String,
}

static MANIFEST_PARTS_CACHE: OnceLock<RwLock<Option<CachedDownloadManifest>>> = OnceLock::new();

fn manifest_parts_cache() -> &'static RwLock<Option<CachedDownloadManifest>> {
    MANIFEST_PARTS_CACHE.get_or_init(|| RwLock::new(None))
}

fn bin_dir_fingerprint(dir: Option<&Path>) -> String {
    let Some(dir) = dir else {
        return String::from("none");
    };
    let mut entries = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let (sz, mt) = entry
                .metadata()
                .ok()
                .map(|m| {
                    let mt = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_nanos());
                    (m.len(), mt)
                })
                .unwrap_or((0, 0));
            entries.push(format!("{name}:{sz}:{mt}"));
        }
    }
    entries.sort();
    sha256_hex(entries.join("|").as_bytes())
}

async fn build_signed_manifest_parts(
    st: &ReleaseHubState,
    base_url: &str,
) -> (Value, Vec<u8>, String, String) {
    let (version, channel) = latest_release_info(st);
    let bin_dir = configured_bin_dir();
    let now_u = now_unix_secs();
    let cache_key = ManifestCacheKey {
        key_id: st.key_id.clone(),
        base_url: base_url.to_string(),
        version: version.clone(),
        channel: channel.clone(),
        dir_fingerprint: bin_dir_fingerprint(bin_dir.as_deref()),
        time_bucket: now_u / 60,
    };
    if let Ok(guard) = manifest_parts_cache().read() {
        if let Some(ref cached) = *guard {
            if cached.key == cache_key {
                return (
                    cached.signed.clone(),
                    cached.canonical.clone(),
                    cached.sig_b64.clone(),
                    cached.checksums.clone(),
                );
            }
        }
    }
    let rows = collect_latest_binaries(base_url).await;
    let mut binaries = Vec::with_capacity(rows.len());
    let mut checksums = String::new();
    for row in rows {
        let fname = artifact_download_filename(&row.tool, &row.target, row.version.as_deref());
        let (available, sha256, size_bytes) = match (row.sha256, row.size_bytes) {
            (Some(digest), Some(sz)) => {
                checksums.push_str(&format!("{digest}  {}-{}\n", row.tool, row.target));
                (true, Value::String(digest), Value::Number(sz.into()))
            }
            _ => (false, Value::Null, Value::Null),
        };
        binaries.push(json!({
            "tool": row.tool,
            "target": row.target,
            "version": row.version,
            "filename": fname,
            "download_url": format!("{base_url}/v1/downloads/{}/{}", row.tool, row.target),
            "versioned_download_url": format!("{base_url}/v1/downloads/{}/{}", row.tool, fname),
            "available": available,
            "sha256": sha256,
            "size_bytes": size_bytes,
        }));
    }

    let oci_components: Vec<Value> = CANDIDATE_DOCKER_TAGS
        .iter()
        .map(|(name, tags)| {
            json!({
                "component": name,
                "oci_repository": format!("fdai/{name}"),
                "candidate_tags": tags,
            })
        })
        .collect();

    let now_u = now_unix_secs();
    let unsigned_body = json!({
        "schema_version": "fdai.release-downloads.v1",
        "topology": "single-global-release-hub",
        "public_base_url": base_url,
        "release_version": version,
        "channel": channel,
        "signed_at": format_unix_rfc3339(now_u),
        "expires_at": format_unix_rfc3339(now_u.saturating_add(MANIFEST_TTL_SECS)),
        "public_key_id": st.key_id,
        "public_key_url": format!("{base_url}/v1/catalog/public-key"),
        "checksums_url": format!("{base_url}/v1/downloads/checksums.txt"),
        "signature_url": format!("{base_url}/v1/downloads/manifest.sig"),
        "one_line_install": {
            "curl": {
                "command": format!("curl -fsSL {base_url}/install | sh"),
                "ga_published": true
            },
            "curl_lifecycle_hub": {
                "command": format!("curl -fsSL {base_url}/install | sh -s -- --tool fdai-hub"),
                "ga_published": true
            },
            "curl_console": {
                "command": format!("curl -fsSL {base_url}/install | sh -s -- --tool fdai-console-v1"),
                "ga_published": true
            },
            "curl_cli": {
                "command": format!("curl -fsSL {base_url}/install | sh -s -- --tool fdaictl"),
                "ga_published": true
            },
            "powershell_cli": {
                "command": format!("& ([scriptblock]::Create((irm {base_url}/install.ps1))) -Tool fdaictl"),
                "ga_published": true
            },
            "curl_log": {
                "command": format!("curl -fsSL {base_url}/install | sh -s -- --tool fdai-log"),
                "ga_published": true
            },
            "powershell_log": {
                "command": format!("& ([scriptblock]::Create((irm {base_url}/install.ps1))) -Tool fdai-log"),
                "ga_published": true
            },
            "powershell_log_win": {
                "command": format!("& ([scriptblock]::Create((irm {base_url}/install.ps1))) -Tool fdai-log-win"),
                "ga_published": true
            },
            "npm": { "command": "npx @fdai/cli@latest", "ga_published": false },
            "bun": { "command": "bunx @fdai/cli@latest", "ga_published": false },
            "uvx_optional": { "command": "uvx fdai-cli", "ga_published": false }
        },
        "user_workflows": {
            "direct_console_web": "fdai-console-v1 --host 127.0.0.1 --port 5290",
            "lifecycle_hub_bootstrap": format!("fdai-hub start --release-hub {base_url}")
        },
        "supported_deployment_matrix": {
            "runtimes": ["aca", "aks"],
            "databases": ["postgres-flex", "postgres-aks", "postgres-aca"],
            "same_region_colocation": true
        },
        "oci_components": oci_components,
        "binaries": binaries
    });
    let canonical = canonical_json_bytes(&unsigned_body);
    let manifest_sha256 = sha256_hex(&canonical);
    let sig_b64 = sign_payload(st, &canonical);

    let mut signed = unsigned_body;
    if let Some(obj) = signed.as_object_mut() {
        obj.insert(String::from("manifest_sha256"), Value::String(manifest_sha256));
        obj.insert(String::from("signature_ed25519"), Value::String(sig_b64.clone()));
    }
    if let Ok(mut guard) = manifest_parts_cache().write() {
        *guard = Some(CachedDownloadManifest {
            key: cache_key,
            signed: signed.clone(),
            canonical: canonical.clone(),
            sig_b64: sig_b64.clone(),
            checksums: checksums.clone(),
        });
    }
    (signed, canonical, sig_b64, checksums)
}

pub fn render_powershell_install_script(base_url: &str, version: &str, channel: &str) -> String {
    let safe_base = sanitize_public_base_url(base_url);
    let safe_version: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let safe_channel: String = channel
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect();
    format!(
        r#"# FDAI Official Windows PowerShell Installer (SHA-256 + Header Verified)
# Release Hub: {safe_base}  Version: {safe_version}  Channel: {safe_channel}
# Usage:
#   irm {safe_base}/install.ps1 | iex
#   & ([scriptblock]::Create((irm {safe_base}/install.ps1))) -Tool fdaictl
param(
  [ValidateSet("fdaictl", "fdai-log", "fdai-log-win", "fdai-console-v1", "fdai-hub")]
  [string]$Tool = "fdaictl",
  [string]$InstallDir = "$env:LOCALAPPDATA\FDAI\bin",
  [string]$HubUrl = "{safe_base}",
  [switch]$SkipPath
)
$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$BaseUrl = $HubUrl.Trim().TrimEnd("/")
if ($BaseUrl -notmatch "^https://" -and $BaseUrl -notmatch "^http://(127\.0\.0\.1|localhost|\[::1\])(:[0-9]+)?$") {{
  throw "Non-loopback -HubUrl must use https:// (got: $BaseUrl)"
}}
$Target = "windows-x86_64"
$ArtifactKey = "$Tool-$Target"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$HeadResp = $null
for ($Attempt = 1; -not $HeadResp; $Attempt++) {{
  $ChecksumsText = (Invoke-WebRequest -Uri "$BaseUrl/v1/downloads/checksums.txt" -UseBasicParsing).Content
  $ExpectedLine = ($ChecksumsText -split "`r?`n") | Where-Object {{ $_ -match ("^[0-9a-fA-F]{{64}}\s+" + [regex]::Escape($ArtifactKey) + "\s*$") }} | Select-Object -First 1
  if (-not $ExpectedLine) {{ throw "Prebuilt binary $ArtifactKey is not yet published on $BaseUrl (/v1/downloads/checksums.txt)" }}
  $ExpectedHash = ($ExpectedLine.Trim() -split "\s+")[0].ToLowerInvariant()
  # The address holds the checksum, so it can only return the program of this list.
  $DownloadUrl = "$BaseUrl/v1/downloads/$Tool/$Target.sha256-$ExpectedHash"
  try {{
    $HeadResp = Invoke-WebRequest -Uri $DownloadUrl -Method Head -UseBasicParsing
  }} catch {{
    if ($Attempt -ge 6) {{ throw }}
    Write-Host "The download did not work. A new version may be going live. Trying again in 10 seconds ($Attempt of 5)..."
    Start-Sleep -Seconds 10
  }}
}}
$HeaderRaw = $HeadResp.Headers["X-FDAI-SHA256"]
if (-not $HeaderRaw) {{ $HeaderRaw = $HeadResp.Headers["x-fdai-sha256"] }}
$HeaderHash = (($HeaderRaw | Select-Object -First 1) -as [string])
if (-not $HeaderHash) {{ throw "Missing X-FDAI-SHA256 verification header from Release Hub." }}
$HeaderHash = $HeaderHash.Trim().ToLowerInvariant()
if ($HeaderHash -ne $ExpectedHash) {{
  throw "Header SHA-256 ($HeaderHash) disagrees with checksums.txt entry for $ArtifactKey ($ExpectedHash)"
}}
$TmpFile = Join-Path $InstallDir "$Tool.$PID.exe.tmp"
try {{
  Invoke-WebRequest -Uri $DownloadUrl -OutFile $TmpFile -UseBasicParsing
  $ActualHash = (Get-FileHash -Path $TmpFile -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($ActualHash -ne $ExpectedHash) {{
    throw "SHA-256 mismatch for $ArtifactKey (expected $ExpectedHash, got $ActualHash)"
  }}
  $DestFile = Join-Path $InstallDir "$Tool.exe"
  Move-Item -Force $TmpFile $DestFile
}} finally {{
  if (Test-Path -LiteralPath $TmpFile) {{ Remove-Item -Force $TmpFile -ErrorAction SilentlyContinue }}
}}
if (-not $SkipPath) {{
  $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
  $Entries = @()
  if ($UserPath) {{ $Entries = $UserPath -split ";" | Where-Object {{ $_ -and $_.Trim() -ne "" }} }}
  $NormalizedDir = $InstallDir.TrimEnd("\")
  $HasDir = $false
  foreach ($Entry in $Entries) {{
    if ($Entry.TrimEnd("\").Equals($NormalizedDir, [System.StringComparison]::OrdinalIgnoreCase)) {{ $HasDir = $true; break }}
  }}
  if (-not $HasDir) {{
    $NewUserPath = if ($Entries.Count -gt 0) {{ ($Entries + $InstallDir) -join ";" }} else {{ $InstallDir }}
    [Environment]::SetEnvironmentVariable("Path", $NewUserPath, "User")
    Write-Host "Added $InstallDir to User PATH."
  }}
  $ProcEntries = @()
  if ($env:PATH) {{ $ProcEntries = $env:PATH -split ";" | Where-Object {{ $_ -and $_.Trim() -ne "" }} }}
  $HasProcDir = $false
  foreach ($Entry in $ProcEntries) {{
    if ($Entry.TrimEnd("\").Equals($NormalizedDir, [System.StringComparison]::OrdinalIgnoreCase)) {{ $HasProcDir = $true; break }}
  }}
  if (-not $HasProcDir) {{ $env:PATH = "$InstallDir;$env:PATH" }}
}}
Write-Host "Installed $Tool ($Target) verified SHA-256=$ActualHash -> $DestFile"
if ($Tool -eq "fdaictl") {{
  Write-Host "Run: fdaictl --help | fdaictl entitlement status | fdaictl log inspect <path>"
}}
"#
    )
}

async fn handle_install_script(
    State(st): State<Arc<ReleaseHubState>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let base_url = resolve_public_base_url(&headers, &st);
    let (version, channel) = latest_release_info(&st);
    let script = render_posix_install_script(&base_url, &version, &channel);
    let raw = script.into_bytes();
    let etag = format!("\"sha256:{}\"", sha256_hex(&raw));
    let resp_hdrs = [
        ("etag", etag.clone()),
        ("cache-control", String::from(PUBLIC_DOWNLOAD_MANIFEST_CACHE_CONTROL)),
        ("x-fdai-release-version", version),
        ("x-fdai-release-channel", channel),
    ];
    if etag_matches(&headers, &etag) {
        return build_response(StatusCode::NOT_MODIFIED, "text/x-shellscript; charset=utf-8", Vec::new(), &resp_hdrs, true);
    }
    build_negotiated_response(
        StatusCode::OK,
        "text/x-shellscript; charset=utf-8",
        raw,
        None,
        &headers,
        &resp_hdrs,
        method == Method::HEAD,
    )
}

async fn handle_powershell_install_script(
    State(st): State<Arc<ReleaseHubState>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let base_url = resolve_public_base_url(&headers, &st);
    let (version, channel) = latest_release_info(&st);
    let script = render_powershell_install_script(&base_url, &version, &channel);
    let raw = script.into_bytes();
    let etag = format!("\"sha256:{}\"", sha256_hex(&raw));
    let resp_hdrs = [
        ("etag", etag.clone()),
        ("cache-control", String::from(PUBLIC_DOWNLOAD_MANIFEST_CACHE_CONTROL)),
        ("x-fdai-release-version", version),
        ("x-fdai-release-channel", channel),
    ];
    if etag_matches(&headers, &etag) {
        return build_response(StatusCode::NOT_MODIFIED, "text/plain; charset=utf-8", Vec::new(), &resp_hdrs, true);
    }
    build_negotiated_response(
        StatusCode::OK,
        "text/plain; charset=utf-8",
        raw,
        None,
        &headers,
        &resp_hdrs,
        method == Method::HEAD,
    )
}

async fn handle_downloads_manifest(
    State(st): State<Arc<ReleaseHubState>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let base_url = resolve_public_base_url(&headers, &st);
    let (signed, _canonical, _sig, _checksums) = build_signed_manifest_parts(&st, &base_url).await;
    let etag = signed
        .get("manifest_sha256")
        .and_then(Value::as_str)
        .map(|s| format!("\"sha256:{s}\""))
        .unwrap_or_default();
    let resp_hdrs = [
        ("etag", etag.clone()),
        ("cache-control", String::from(PUBLIC_DOWNLOAD_MANIFEST_CACHE_CONTROL)),
    ];
    if !etag.is_empty() && etag_matches(&headers, &etag) {
        return build_response(
            StatusCode::NOT_MODIFIED,
            "application/json",
            Vec::new(),
            &resp_hdrs,
            true,
        );
    }
    let bytes = serde_json::to_vec(&signed).unwrap_or_else(|_| b"{}".to_vec());
    build_negotiated_response(
        StatusCode::OK,
        "application/json",
        bytes,
        None,
        &headers,
        &resp_hdrs,
        method == Method::HEAD,
    )
}

async fn handle_downloads_manifest_sig(
    State(st): State<Arc<ReleaseHubState>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
    use fdai_http_runtime::base64::Engine as _;

    let base_url = resolve_public_base_url(&headers, &st);
    let (_signed, canonical, sig_b64, _checksums) = build_signed_manifest_parts(&st, &base_url).await;
    let body = format!(
        "key_id: {}\nsig_b64: {}\ncanonical_b64: {}\n",
        st.key_id,
        sig_b64,
        B64.encode(&canonical)
    );
    let raw = body.into_bytes();
    let etag = format!("\"sha256:{}\"", sha256_hex(&raw));
    let resp_hdrs = [
        ("etag", etag.clone()),
        ("cache-control", String::from(PUBLIC_DOWNLOAD_MANIFEST_CACHE_CONTROL)),
    ];
    if etag_matches(&headers, &etag) {
        return build_response(StatusCode::NOT_MODIFIED, "text/plain; charset=utf-8", Vec::new(), &resp_hdrs, true);
    }
    build_negotiated_response(
        StatusCode::OK,
        "text/plain; charset=utf-8",
        raw,
        None,
        &headers,
        &resp_hdrs,
        method == Method::HEAD,
    )
}

async fn handle_downloads_checksums(
    State(st): State<Arc<ReleaseHubState>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let base_url = resolve_public_base_url(&headers, &st);
    let (_signed, _canonical, _sig, checksums) = build_signed_manifest_parts(&st, &base_url).await;
    let etag = format!("\"sha256:{}\"", sha256_hex(checksums.as_bytes()));
    let resp_hdrs = [
        ("etag", etag.clone()),
        ("cache-control", String::from(PUBLIC_DOWNLOAD_MANIFEST_CACHE_CONTROL)),
    ];
    if etag_matches(&headers, &etag) {
        return build_response(
            StatusCode::NOT_MODIFIED,
            "text/plain; charset=utf-8",
            Vec::new(),
            &resp_hdrs,
            true,
        );
    }
    build_negotiated_response(
        StatusCode::OK,
        "text/plain; charset=utf-8",
        checksums.into_bytes(),
        None,
        &headers,
        &resp_hdrs,
        method == Method::HEAD,
    )
}

/// Splits `<target>.sha256-<digest>`. A target without a digest means the current program.
fn split_pinned_digest(target: &str) -> Result<(&str, Option<&str>), &'static str> {
    let Some((base, digest)) = target.split_once(PINNED_DIGEST_MARKER) else {
        return Ok((target, None));
    };
    if digest.len() == 64 && digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok((base, Some(digest)))
    } else {
        Err("invalid_download_digest")
    }
}

async fn serve_download_from_dir(
    bin_dir: Option<&Path>,
    tool: &str,
    target: &str,
    method: Method,
    headers: &HeaderMap,
) -> Response {
    let valid_tool = match ALLOWED_DOWNLOAD_TOOLS.iter().copied().find(|&t| t == tool) {
        Some(t) => t,
        None => {
            return json_resp(
                StatusCode::BAD_REQUEST,
                &json!({
                    "error": "unsupported_download_tool",
                    "allowed_tools": ALLOWED_DOWNLOAD_TOOLS,
                    "allowed_targets": ALLOWED_DOWNLOAD_TARGETS,
                }),
                &[],
                false,
            );
        }
    };
    let resolved = split_pinned_digest(target).and_then(|(base, pinned)| {
        resolve_target_from_slug_or_filename(bin_dir, valid_tool, base)
            .map(|(target, version, explicit)| (target, version, explicit, pinned))
    });
    let (valid_target, requested_version, explicit_version, pinned_digest) =
        match resolved {
            Ok(resolved) => resolved,
            Err(code) => {
                return json_resp(
                    StatusCode::BAD_REQUEST,
                    &json!({
                        "error": code,
                        "allowed_tools": ALLOWED_DOWNLOAD_TOOLS,
                        "allowed_targets": ALLOWED_DOWNLOAD_TARGETS,
                    }),
                    &[],
                    false,
                );
            }
        };
    let sem = download_semaphore();
    let Ok(permit) = sem.try_acquire_owned() else {
        return json_resp(
            StatusCode::TOO_MANY_REQUESTS,
            &json!({"error": "download_concurrency_limit_reached"}),
            &[],
            false,
        );
    };
    let Some((path, size, mtime, resolved_version)) = bin_dir.and_then(|dir| {
        resolve_artifact_file_for_version(
            dir,
            valid_tool,
            valid_target,
            requested_version.as_deref(),
            explicit_version,
        )
    }) else {
        return json_resp(
            StatusCode::NOT_FOUND,
            &json!({
                "error": "binary_artifact_not_published",
                "tool": valid_tool,
                "target": valid_target,
                "hint": "Stage signed release binaries under FDAI_RELEASE_HUB_BIN_DIR as <tool>-<target>."
            }),
            &[],
            false,
        );
    };
    let Some((digest, sz)) = cached_artifact_meta(path.clone(), size, mtime).await else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "artifact_digest_failed"}),
            &[],
            false,
        );
    };
    if pinned_digest.is_some_and(|pinned| pinned != digest) {
        return json_resp(
            StatusCode::NOT_FOUND,
            &json!({
                "error": "download_digest_not_current",
                "tool": valid_tool,
                "target": valid_target,
                "hint": "Read /v1/downloads/checksums.txt again. A new version was published."
            }),
            &[],
            false,
        );
    }
    let etag = format!("\"sha256:{digest}\"");
    let cache_control = if explicit_version || pinned_digest.is_some() {
        PUBLIC_IMMUTABLE_ARTIFACT_CACHE_CONTROL
    } else {
        PUBLIC_DOWNLOAD_MANIFEST_CACHE_CONTROL
    };
    let content_type = if valid_target.ends_with("-zip") {
        "application/zip"
    } else {
        "application/octet-stream"
    };
    let download_filename =
        artifact_download_filename(valid_tool, valid_target, resolved_version.as_deref());
    let disposition = format!("attachment; filename=\"{download_filename}\"");
    if etag_matches(headers, &etag) {
        return build_response(
            StatusCode::NOT_MODIFIED,
            content_type,
            Vec::new(),
            &[
                ("etag", etag),
                ("cache-control", String::from(cache_control)),
                ("x-fdai-sha256", digest),
            ],
            true,
        );
    }
    if method == Method::HEAD {
        return build_response(
            StatusCode::OK,
            content_type,
            Vec::new(),
            &[
                ("etag", etag),
                ("cache-control", String::from(cache_control)),
                ("x-fdai-sha256", digest),
                ("content-length", sz.to_string()),
                ("content-disposition", disposition),
            ],
            true,
        );
    }
    let Ok(file) = tokio::fs::File::open(&path).await else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "artifact_read_failed"}),
            &[],
            false,
        );
    };
    let file_stream = fdai_http_runtime::futures_util::stream::unfold(
        (file, permit, vec![0u8; DOWNLOAD_STREAM_CHUNK_BYTES]),
        |(mut file, permit, mut buf)| async move {
            use tokio::io::AsyncReadExt as _;
            match file.read(&mut buf).await {
                Ok(0) => None,
                Ok(n) => {
                    let chunk = Bytes::copy_from_slice(&buf[..n]);
                    Some((Ok::<Bytes, std::io::Error>(chunk), (file, permit, buf)))
                }
                Err(err) => Some((Err(err), (file, permit, buf))),
            }
        },
    );
    let mut b = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, cache_control)
        .header(HeaderName::from_static("x-content-type-options"), "nosniff")
        .header(HeaderName::from_static("x-frame-options"), "DENY")
        .header(HeaderName::from_static("referrer-policy"), "no-referrer")
        .header(
            HeaderName::from_static("content-security-policy"),
            "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'",
        );
    for (k, v) in [
        ("etag", etag),
        ("x-fdai-sha256", digest),
        ("content-length", sz.to_string()),
        ("content-disposition", disposition),
    ] {
        if let (Ok(hn), Ok(hv)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(&v)) {
            b = b.header(hn, hv);
        }
    }
    b.body(Body::from_stream(file_stream))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

async fn handle_downloads_index_css(method: Method, headers: HeaderMap) -> Response {
    let raw = DOWNLOADS_INDEX_CSS.as_bytes().to_vec();
    let etag = format!("\"sha256:{}\"", sha256_hex(&raw));
    let resp_hdrs = [
        ("etag", etag.clone()),
        ("cache-control", String::from(PUBLIC_STATIC_CSS_CACHE_CONTROL)),
    ];
    if etag_matches(&headers, &etag) {
        return build_response(StatusCode::NOT_MODIFIED, "text/css; charset=utf-8", Vec::new(), &resp_hdrs, true);
    }
    build_negotiated_response(
        StatusCode::OK,
        "text/css; charset=utf-8",
        raw,
        None,
        &headers,
        &resp_hdrs,
        method == Method::HEAD,
    )
}

async fn handle_downloads_index_root(
    State(st): State<Arc<ReleaseHubState>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let base_url = resolve_public_base_url(&headers, &st);
    let (version, channel) = latest_release_info(&st);
    let rows = collect_published_binaries(&base_url).await;
    render_root_index_response(
        &base_url,
        &version,
        &channel,
        &rows,
        &headers,
        method == Method::HEAD,
    )
}

fn validate_tool_slug(tool: &str) -> Result<&'static str, (StatusCode, &'static str)> {
    let trimmed = tool.trim();
    if trimmed.is_empty()
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err((StatusCode::BAD_REQUEST, "invalid_tool_slug"));
    }
    PUBLIC_INDEX_DOWNLOAD_TOOLS
        .iter()
        .copied()
        .find(|t| *t == trimmed)
        .ok_or((StatusCode::NOT_FOUND, "download_directory_not_found"))
}

async fn handle_downloads_index_tool(
    State(st): State<Arc<ReleaseHubState>>,
    AxPath(tool): AxPath<String>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let valid_tool = match validate_tool_slug(&tool) {
        Ok(t) => t,
        Err((status, code)) => {
            return json_resp(
                status,
                &json!({
                    "error": code,
                    "allowed_tools": PUBLIC_INDEX_DOWNLOAD_TOOLS,
                }),
                &[],
                method == Method::HEAD,
            );
        }
    };
    let base_url = resolve_public_base_url(&headers, &st);
    let (version, channel) = latest_release_info(&st);
    let rows = collect_published_binaries(&base_url).await;
    render_tool_index_response(
        &base_url,
        &version,
        &channel,
        valid_tool,
        &rows,
        &headers,
        method == Method::HEAD,
    )
}

async fn handle_download_binary(
    AxPath((tool, target)): AxPath<(String, String)>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let bin_dir = configured_bin_dir();
    serve_download_from_dir(bin_dir.as_deref(), &tool, &target, method, &headers).await
}

pub fn build_downloads_routes() -> Router<Arc<ReleaseHubState>> {
    Router::new()
        .route("/install", get(handle_install_script).head(handle_install_script))
        .route("/install.sh", get(handle_install_script).head(handle_install_script))
        .route(
            "/install.ps1",
            get(handle_powershell_install_script).head(handle_powershell_install_script),
        )
        .route(
            "/v1/downloads",
            get(handle_downloads_index_root).head(handle_downloads_index_root),
        )
        .route(
            "/v1/downloads/",
            get(handle_downloads_index_root).head(handle_downloads_index_root),
        )
        .route(
            "/v1/downloads/index.css",
            get(handle_downloads_index_css).head(handle_downloads_index_css),
        )
        .route(
            "/v1/downloads/manifest",
            get(handle_downloads_manifest).head(handle_downloads_manifest),
        )
        .route(
            "/v1/downloads/manifest.sig",
            get(handle_downloads_manifest_sig).head(handle_downloads_manifest_sig),
        )
        .route(
            "/v1/downloads/checksums.txt",
            get(handle_downloads_checksums).head(handle_downloads_checksums),
        )
        .route(
            "/v1/downloads/{tool}",
            get(handle_downloads_index_tool).head(handle_downloads_index_tool),
        )
        .route(
            "/v1/downloads/{tool}/",
            get(handle_downloads_index_tool).head(handle_downloads_index_tool),
        )
        .route(
            "/v1/downloads/{tool}/{target}",
            get(handle_download_binary).head(handle_download_binary),
        )
}

#[cfg(test)]
#[path = "hub_downloads_tests.rs"]
mod tests;
