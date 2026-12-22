//! Global Release Hub one-line installer (`GET /install`, `GET /install.sh`),
//! Ed25519-signed downloads manifest (`GET /v1/downloads/manifest`, `/v1/downloads/manifest.sig`),
//! exact tuple checksums (`GET /v1/downloads/checksums.txt`), and bounded, symlink-safe
//! Pure-Rust binary distribution (`GET /v1/downloads/{tool}/{target}`).

use crate::hub_downloads_index::{
    artifact_download_filename, render_root_index_response, render_tool_index_response,
    PublishedBinary, DOWNLOADS_INDEX_CSS,
};
use crate::hub_routes::{build_response, etag_matches, json_resp};
use crate::hub_state::{
    canonical_json_bytes, format_unix_rfc3339, now_unix_secs, sha256_hex, ReleaseHubState,
    CANDIDATE_DOCKER_TAGS,
};
use fdai_http_runtime::axum::extract::{Path as AxPath, State};
use fdai_http_runtime::axum::http::{header, HeaderMap, Method, StatusCode};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::axum::routing::get;
use fdai_http_runtime::axum::Router;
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

pub const ALLOWED_DOWNLOAD_TOOLS: &[&str] = &[
    "fdai-console-v1",
    "fdai-console-v4",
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

for tool in $TOOLS; do
  artifact="${{tool}}-${{TARGET}}"
  manifest_sha="$(awk -v a="$artifact" '$2 == a {{print $1; exit}}' "$CHECKSUMS_TXT")"
  if [ -z "$manifest_sha" ]; then
    echo "[fdai-install] ERROR: Prebuilt binary ${{artifact}} is not yet published on ${{HUB_URL}} (/v1/downloads/checksums.txt)." >&2
    echo "[fdai-install] Run from source instead:" >&2
    echo "  git clone https://github.com/dotnetpower/fdai.git && cd fdai && make lifecycle-hub-up" >&2
    exit 1
  fi
  url="${{HUB_URL}}/v1/downloads/${{tool}}/${{TARGET}}"
  out="$TMP_DIR/${{tool}}"
  hdr="$TMP_DIR/${{tool}}.headers"
  echo "[fdai-install] Downloading ${{artifact}}..."
  if ! curl_fetch -D "$hdr" "$url" -o "$out"; then
    echo "[fdai-install] ERROR: Binary ${{artifact}} failed to download from ${{HUB_URL}}." >&2
    exit 1
  fi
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
done

echo ""
echo "[fdai-install] Done. Ensure ${{INSTALL_DIR}} is on your PATH, then choose your workflow:"
echo "  1) Direct Console Web (local / quick test): fdai-console-v1 --host 127.0.0.1 --port 5290"
echo "  2) Lifecycle Hub guided Azure install (ACA/AKS x Managed/Self-hosted PG): fdai-hub start --release-hub ${{HUB_URL}}"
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

async fn build_signed_manifest_parts(
    st: &ReleaseHubState,
    base_url: &str,
) -> (Value, Vec<u8>, String, String) {
    let (version, channel) = latest_release_info(st);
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
$ChecksumsText = (Invoke-WebRequest -Uri "$BaseUrl/v1/downloads/checksums.txt" -UseBasicParsing).Content
$ExpectedLine = ($ChecksumsText -split "`r?`n") | Where-Object {{ $_ -match ("^[0-9a-fA-F]{{64}}\s+" + [regex]::Escape($ArtifactKey) + "\s*$") }} | Select-Object -First 1
if (-not $ExpectedLine) {{ throw "Prebuilt binary $ArtifactKey is not yet published on $BaseUrl (/v1/downloads/checksums.txt)" }}
$ExpectedHash = ($ExpectedLine.Trim() -split "\s+")[0].ToLowerInvariant()
$DownloadUrl = "$BaseUrl/v1/downloads/$Tool/$Target"
$HeadResp = Invoke-WebRequest -Uri $DownloadUrl -Method Head -UseBasicParsing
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
    build_response(
        StatusCode::OK,
        "text/x-shellscript; charset=utf-8",
        script.into_bytes(),
        &[
            ("x-fdai-release-version", version),
            ("x-fdai-release-channel", channel),
        ],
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
    build_response(
        StatusCode::OK,
        "text/plain; charset=utf-8",
        script.into_bytes(),
        &[
            ("x-fdai-release-version", version),
            ("x-fdai-release-channel", channel),
        ],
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
    if !etag.is_empty() && etag_matches(&headers, &etag) {
        return build_response(
            StatusCode::NOT_MODIFIED,
            "application/json",
            Vec::new(),
            &[("etag", etag)],
            true,
        );
    }
    json_resp(StatusCode::OK, &signed, &[("etag", etag)], method == Method::HEAD)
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
    build_response(
        StatusCode::OK,
        "text/plain; charset=utf-8",
        body.into_bytes(),
        &[],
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
    if etag_matches(&headers, &etag) {
        return build_response(
            StatusCode::NOT_MODIFIED,
            "text/plain; charset=utf-8",
            Vec::new(),
            &[("etag", etag)],
            true,
        );
    }
    build_response(
        StatusCode::OK,
        "text/plain; charset=utf-8",
        checksums.into_bytes(),
        &[("etag", etag)],
        method == Method::HEAD,
    )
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
    let (valid_target, requested_version, explicit_version) =
        match resolve_target_from_slug_or_filename(bin_dir, valid_tool, target) {
            Ok(triple) => triple,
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
    let Ok(_permit) = sem.try_acquire_owned() else {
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
    let etag = format!("\"sha256:{digest}\"");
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
            &[("etag", etag), ("x-fdai-sha256", digest)],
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
                ("x-fdai-sha256", digest),
                ("content-length", sz.to_string()),
                ("content-disposition", disposition),
            ],
            true,
        );
    }
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "artifact_read_failed"}),
            &[],
            false,
        );
    };
    build_response(
        StatusCode::OK,
        content_type,
        bytes,
        &[
            ("etag", etag),
            ("x-fdai-sha256", digest),
            ("content-length", sz.to_string()),
            ("content-disposition", disposition),
        ],
        false,
    )
}

async fn handle_downloads_index_css(method: Method) -> Response {
    build_response(
        StatusCode::OK,
        "text/css; charset=utf-8",
        DOWNLOADS_INDEX_CSS.as_bytes().to_vec(),
        &[],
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
mod tests {
    use super::*;
    use crate::hub_routes::build_release_hub_router_with_state;
    use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
    use fdai_http_runtime::hyper::body::Bytes;
    use fdai_http_runtime::hyper::Request as HyperRequest;
    use fdai_http_runtime::hyper_util::client::legacy::Client;
    use fdai_http_runtime::hyper_util::rt::TokioExecutor;

    #[test]
    fn sanitize_base_url_blocks_shell_injection_and_falls_back() {
        assert_eq!(
            sanitize_public_base_url("https://hub.msfdai.com/"),
            "https://hub.msfdai.com"
        );
        assert_eq!(
            sanitize_public_base_url("http://127.0.0.1:8022"),
            "http://127.0.0.1:8022"
        );
        assert_eq!(
            sanitize_public_base_url("https://hub.msfdai.com; rm -rf /"),
            DEFAULT_PUBLIC_RELEASE_HUB_URL
        );
        assert_eq!(
            sanitize_public_base_url("https://hub.msfdai.com$(whoami)"),
            DEFAULT_PUBLIC_RELEASE_HUB_URL
        );
        assert_eq!(
            sanitize_public_base_url("ftp://evil.example.com"),
            DEFAULT_PUBLIC_RELEASE_HUB_URL
        );
    }

    #[test]
    fn resolve_public_base_url_rejects_untrusted_host_header_injection() {
        let st = ReleaseHubState::open_ephemeral();
        let mut evil_headers = HeaderMap::new();
        evil_headers.insert(header::HOST, "evil.attacker.example".parse().unwrap());
        assert_eq!(
            resolve_public_base_url(&evil_headers, &st),
            DEFAULT_PUBLIC_RELEASE_HUB_URL
        );
        let mut local_headers = HeaderMap::new();
        local_headers.insert(header::HOST, "127.0.0.1:18022".parse().unwrap());
        assert_eq!(
            resolve_public_base_url(&local_headers, &st),
            "http://127.0.0.1:18022"
        );
    }

    #[test]
    fn validate_download_slugs_rejects_traversal_and_unknown_inputs() {
        assert_eq!(
            validate_download_slugs("fdai-hub", "linux-x86_64"),
            Ok(("fdai-hub", "linux-x86_64"))
        );
        assert_eq!(
            validate_download_slugs("fdai-console-v1", "darwin-aarch64"),
            Ok(("fdai-console-v1", "darwin-aarch64"))
        );
        assert!(validate_download_slugs("../etc/passwd", "linux-x86_64").is_err());
        assert!(validate_download_slugs("fdai-hub", "../../etc/shadow").is_err());
        assert!(validate_download_slugs("unknown-bin", "linux-x86_64").is_err());
        assert!(validate_download_slugs("fdai-hub", "solaris-sparc").is_err());
        assert_eq!(
            validate_download_slugs("fdai-log", "windows-x86_64"),
            Ok(("fdai-log", "windows-x86_64"))
        );
        assert_eq!(
            validate_download_slugs("fdai-log", "linux-x86_64"),
            Ok(("fdai-log", "linux-x86_64"))
        );
        assert_eq!(
            validate_download_slugs("fdai-log-win", "windows-x86_64"),
            Ok(("fdai-log-win", "windows-x86_64"))
        );
        assert_eq!(
            validate_download_slugs("fdai-log-win", "windows-x86_64-zip"),
            Ok(("fdai-log-win", "windows-x86_64-zip"))
        );
    }

    #[test]
    fn install_script_enforces_tls_exact_checksum_tuple_and_atomic_mv() {
        let script = render_posix_install_script("https://hub.msfdai.com", "1.2.3", "RELEASE");
        assert!(script.contains("set -eu"));
        assert!(script.contains("umask 077"));
        assert!(script.contains("command -v curl"));
        assert!(script.contains("--proto '=https' --tlsv1.2"));
        assert!(script.contains("Non-loopback --hub-url must use https://"));
        assert!(script.contains("/v1/downloads/checksums.txt"));
        assert!(script.contains("/v1/downloads/manifest.sig"));
        assert!(script.contains("STAGED_TMP=\"${INSTALL_DIR}/.${tool}.tmp.$$\""));
        assert!(script.contains("fdai-console-v1 --host 127.0.0.1 --port 5290"));
        assert!(script.contains("fdai-hub start --release-hub https://hub.msfdai.com"));
        assert!(script.contains("fdai-log"));
        let ps1 = render_powershell_install_script("https://hub.msfdai.com", "0.9.0", "RELEASE");
        assert!(ps1.contains("[string]$Tool = \"fdaictl\""));
        assert!(ps1.contains("Non-loopback -HubUrl must use https://"));
        assert!(ps1.contains("X-FDAI-SHA256"));
        assert!(ps1.contains("Get-FileHash -Path $TmpFile -Algorithm SHA256"));
        assert!(ps1.contains("/v1/downloads/checksums.txt"));
        assert!(ps1.contains("SetEnvironmentVariable(\"Path\", $NewUserPath, \"User\")"));
        assert!(ps1.contains("fdai-log"));
        assert!(ps1.contains("windows-x86_64"));
    }

    #[tokio::test]
    async fn release_hub_router_serves_signed_manifest_checksums_sig_and_blocks_bad_slugs() {
        let state = ReleaseHubState::open_ephemeral();
        let app = build_release_hub_router_with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();

        let resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/install"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let install_body =
            String::from_utf8(resp.into_body().collect().await.unwrap().to_bytes().to_vec())
                .unwrap();
        assert!(install_body.contains("checksums.txt"));

        let resp2 = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/manifest"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp2.status(), StatusCode::OK);
        let etag = resp2
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .unwrap()
            .to_string();
        let manifest_json: Value =
            serde_json::from_slice(&resp2.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(manifest_json["topology"], "single-global-release-hub");
        assert!(!manifest_json["signature_ed25519"].as_str().unwrap_or("").is_empty());
        assert_eq!(manifest_json["one_line_install"]["curl"]["ga_published"], true);
        assert_eq!(manifest_json["one_line_install"]["curl_cli"]["ga_published"], true);
        assert_eq!(manifest_json["one_line_install"]["powershell_cli"]["ga_published"], true);
        assert_eq!(manifest_json["one_line_install"]["npm"]["ga_published"], false);

        // ETag 304 check
        let resp304 = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/manifest"))
                    .header("if-none-match", etag)
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp304.status(), StatusCode::NOT_MODIFIED);

        // manifest.sig & checksums.txt endpoints return 200
        let sig_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/manifest.sig"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sig_resp.status(), StatusCode::OK);
        let sig_txt =
            String::from_utf8(sig_resp.into_body().collect().await.unwrap().to_bytes().to_vec())
                .unwrap();
        assert!(sig_txt.contains("sig_b64:"));
        assert!(sig_txt.contains("canonical_b64:"));

        let chk_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/checksums.txt"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(chk_resp.status(), StatusCode::OK);

        let bad_slug = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/evil-bin/linux-x86_64"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_slug.status(), StatusCode::BAD_REQUEST);

        srv.abort();
    }

    #[tokio::test]
    async fn release_hub_serves_fdai_log_win_exe_and_zip_artifacts() {
        let tmp = std::env::temp_dir().join(format!(
            "fdai-rh-dl-test-{}-{}",
            std::process::id(),
            now_unix_secs()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let zip_v1_bytes = b"PK\x03\x04-encrypted-zip-test-payload-v0.1.1";
        let zip_v2_bytes = b"PK\x03\x04-encrypted-zip-test-payload-v0.1.2";
        let log_bytes = b"ELF-fdai-log-test-payload";
        let ctl_bytes = b"ELF-fdaictl-test-payload";
        fs::write(tmp.join("fdai-log-win.version"), "0.1.2\n").unwrap();
        fs::write(tmp.join("fdai-log-win-0.1.1-windows-x86_64.zip"), zip_v1_bytes).unwrap();
        fs::write(tmp.join("fdai-log-win-0.1.2-windows-x86_64.zip"), zip_v2_bytes).unwrap();
        fs::write(tmp.join("fdai-log.version"), "0.1.0\n").unwrap();
        fs::write(tmp.join("fdai-log-linux-x86_64"), log_bytes).unwrap();
        fs::write(tmp.join("fdaictl-linux-x86_64"), ctl_bytes).unwrap();
        fs::write(tmp.join("fdai-hub-linux-x86_64"), ctl_bytes).unwrap();

        let headers = HeaderMap::new();
        // Legacy target slug resolves to the latest version (0.1.2)
        for zip_slug in ["windows-x86_64-zip", "fdai-log-win-0.1.2-windows-x86_64.zip"] {
            let zip_resp = serve_download_from_dir(
                Some(tmp.as_path()),
                "fdai-log-win",
                zip_slug,
                Method::GET,
                &headers,
            )
            .await;
            assert_eq!(zip_resp.status(), StatusCode::OK);
            assert_eq!(
                zip_resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok()),
                Some("application/zip")
            );
            assert_eq!(
                zip_resp
                    .headers()
                    .get("content-disposition")
                    .and_then(|v| v.to_str().ok()),
                Some("attachment; filename=\"fdai-log-win-0.1.2-windows-x86_64.zip\"")
            );
            let zip_body = fdai_http_runtime::axum::body::to_bytes(zip_resp.into_body(), 1024)
                .await
                .unwrap();
            assert_eq!(zip_body.as_ref(), zip_v2_bytes);
        }

        // Previous retained version (0.1.1) remains independently downloadable
        let prev_resp = serve_download_from_dir(
            Some(tmp.as_path()),
            "fdai-log-win",
            "fdai-log-win-0.1.1-windows-x86_64.zip",
            Method::GET,
            &headers,
        )
        .await;
        assert_eq!(prev_resp.status(), StatusCode::OK);
        assert_eq!(
            prev_resp
                .headers()
                .get("content-disposition")
                .and_then(|v| v.to_str().ok()),
            Some("attachment; filename=\"fdai-log-win-0.1.1-windows-x86_64.zip\"")
        );
        let prev_body = fdai_http_runtime::axum::body::to_bytes(prev_resp.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(prev_body.as_ref(), zip_v1_bytes);

        // Non-existent explicit version returns 404 (never silently falls back to latest)
        let missing_ver = serve_download_from_dir(
            Some(tmp.as_path()),
            "fdai-log-win",
            "fdai-log-win-0.9.9-windows-x86_64.zip",
            Method::GET,
            &headers,
        )
        .await;
        assert_eq!(missing_ver.status(), StatusCode::NOT_FOUND);

        // Unversioned legacy file for fdai-log still resolves under its versioned URL
        let log_resp = serve_download_from_dir(
            Some(tmp.as_path()),
            "fdai-log",
            "fdai-log-0.1.0-linux-x86_64",
            Method::GET,
            &headers,
        )
        .await;
        assert_eq!(log_resp.status(), StatusCode::OK);

        let published = collect_published_binaries_from(Some(tmp.as_path())).await;
        assert!(published.iter().any(|r| {
            r.tool == "fdai-log-win"
                && r.target == "windows-x86_64-zip"
                && r.version.as_deref() == Some("0.1.1")
                && r.sha256.is_some()
                && r.mtime_secs.is_some()
        }));
        assert!(published.iter().any(|r| {
            r.tool == "fdai-log-win"
                && r.target == "windows-x86_64-zip"
                && r.version.as_deref() == Some("0.1.2")
                && r.sha256.is_some()
        }));
        assert!(!published.iter().any(|r| {
            r.tool == "fdai-log" && r.target == "windows-x86_64-zip"
        }));

        // Latest-only view for signed manifest/checksums selects only 0.1.2
        let latest = collect_latest_binaries_from(Some(tmp.as_path())).await;
        let win_latest: Vec<&PublishedBinary> = latest
            .iter()
            .filter(|r| r.tool == "fdai-log-win" && r.sha256.is_some())
            .collect();
        assert_eq!(win_latest.len(), 1);
        assert_eq!(win_latest[0].version.as_deref(), Some("0.1.2"));

        // Direct downloads for non-indexed installer tools still work
        let ctl_resp = serve_download_from_dir(
            Some(tmp.as_path()),
            "fdaictl",
            "linux-x86_64",
            Method::GET,
            &headers,
        )
        .await;
        assert_eq!(ctl_resp.status(), StatusCode::OK);

        let root_html_resp = render_root_index_response(
            "https://hub.msfdai.com",
            "0.1.1",
            "RELEASE",
            &published,
            &headers,
            false,
        );
        assert_eq!(root_html_resp.status(), StatusCode::OK);
        let root_html = String::from_utf8(
            fdai_http_runtime::axum::body::to_bytes(root_html_resp.into_body(), 65536)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(root_html.contains("<h1>Index of /v1/downloads</h1>"));
        assert!(root_html.contains("Last modified"));
        assert!(root_html.contains("<pre>"));
        assert!(root_html.contains("<a href=\"/v1/downloads/fdai-log/\">fdai-log/</a>"));
        assert!(root_html.contains("<a href=\"/v1/downloads/fdai-log-win/\">fdai-log-win/</a>"));
        assert!(!root_html.contains("fdai-hub/"));
        assert!(!root_html.contains("fdaictl/"));
        assert!(!root_html.contains("fdai-console-v1/"));
        assert!(!root_html.contains("checksums.txt"));
        assert!(!root_html.contains("/v1/downloads/manifest"));
        assert!(!root_html.contains("manifest.sig"));
        assert!(!root_html.contains("class=\"card\""));

        let mut json_headers = HeaderMap::new();
        json_headers.insert(header::ACCEPT, header::HeaderValue::from_static("application/json"));
        let root_json_resp = render_root_index_response(
            "https://hub.msfdai.com",
            "0.1.1",
            "RELEASE",
            &published,
            &json_headers,
            false,
        );
        assert_eq!(root_json_resp.status(), StatusCode::OK);
        let root_json: Value = serde_json::from_slice(
            &fdai_http_runtime::axum::body::to_bytes(root_json_resp.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(root_json["schema_version"], "fdai.release-downloads-index.v1");
        assert_eq!(root_json["published_file_count"], 3);
        let dir_tools: Vec<&str> = root_json["directories"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d["tool"].as_str())
            .collect();
        assert_eq!(dir_tools, vec!["fdai-log", "fdai-log-win"]);
        assert_eq!(root_json["files"].as_array().unwrap().len(), 0);

        let tool_html_resp = render_tool_index_response(
            "https://hub.msfdai.com",
            "0.1.1",
            "RELEASE",
            "fdai-log-win",
            &published,
            &headers,
            false,
        );
        assert_eq!(tool_html_resp.status(), StatusCode::OK);
        let tool_html = String::from_utf8(
            fdai_http_runtime::axum::body::to_bytes(tool_html_resp.into_body(), 65536)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(tool_html.contains("<h1>Index of /v1/downloads/fdai-log-win</h1>"));
        assert!(tool_html.contains("<a href=\"/v1/downloads/\">Parent Directory</a>"));
        let pos_v2 = tool_html
            .find("<a href=\"/v1/downloads/fdai-log-win/fdai-log-win-0.1.2-windows-x86_64.zip\">fdai-log-win-0.1.2-windows-x86_64.zip</a>")
            .expect("v0.1.2 zip must be listed");
        let pos_v1 = tool_html
            .find("<a href=\"/v1/downloads/fdai-log-win/fdai-log-win-0.1.1-windows-x86_64.zip\">fdai-log-win-0.1.1-windows-x86_64.zip</a>")
            .expect("v0.1.1 zip must remain listed");
        assert!(pos_v2 < pos_v1, "newest version must sort before older versions");
        assert!(!tool_html.contains("Code signing policy"));
        assert!(!tool_html.contains("SignPath"));
        assert!(!root_html.contains("Code signing policy"));

        assert!(validate_tool_slug("fdai-log").is_ok());
        assert!(validate_tool_slug("fdai-log-win").is_ok());
        assert_eq!(
            validate_tool_slug("fdaictl").err().map(|(s, _)| s),
            Some(StatusCode::NOT_FOUND)
        );
        assert_eq!(
            validate_tool_slug("fdai-hub").err().map(|(s, _)| s),
            Some(StatusCode::NOT_FOUND)
        );
        assert_eq!(
            validate_tool_slug("unknown-tool").err().map(|(s, _)| s),
            Some(StatusCode::NOT_FOUND)
        );
        assert_eq!(
            validate_tool_slug("INVALID_TOOL").err().map(|(s, _)| s),
            Some(StatusCode::BAD_REQUEST)
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn release_hub_router_serves_downloads_directory_listing_and_css() {
        let state = ReleaseHubState::open_ephemeral();
        let app = build_release_hub_router_with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();

        for path in [
            "/v1/downloads",
            "/v1/downloads/",
            "/v1/downloads/fdai-log",
            "/v1/downloads/fdai-log/",
            "/v1/downloads/fdai-log-win",
            "/v1/downloads/fdai-log-win/",
        ] {
            let resp = client
                .request(
                    HyperRequest::builder()
                        .method("GET")
                        .uri(format!("http://127.0.0.1:{port}{path}"))
                        .body(Full::new(Bytes::new()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "expected 200 for {path}");
            let ct = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert!(ct.starts_with("text/html"), "expected text/html for {path}, got {ct}");
        }

        for hidden_dir in ["/v1/downloads/fdaictl/", "/v1/downloads/fdai-hub/", "/v1/downloads/not-a-tool/"] {
            let hidden_resp = client
                .request(
                    HyperRequest::builder()
                        .method("GET")
                        .uri(format!("http://127.0.0.1:{port}{hidden_dir}"))
                        .body(Full::new(Bytes::new()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                hidden_resp.status(),
                StatusCode::NOT_FOUND,
                "expected 404 for {hidden_dir}"
            );
        }

        let css_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/index.css"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(css_resp.status(), StatusCode::OK);
        assert!(css_resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .starts_with("text/css"));

        // Verify static /v1/downloads/manifest still resolves ahead of /{tool}
        let manifest_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/manifest"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(manifest_resp.status(), StatusCode::OK);
        assert_eq!(
            manifest_resp.headers().get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/json")
        );

        let missing_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/not-a-tool/"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);

        server.abort();
    }
}
