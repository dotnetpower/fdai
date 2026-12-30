// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Streaming readers for raw files, directories, GZIP, ZIP, and TAR/TAR.GZ archives.
//!
//! Designed for constant-RAM streaming across multi-hundred-GB log exports with zero unsafe code.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Instant;

use flate2::read::{DeflateDecoder, MultiGzDecoder};
use serde_json::Value;

use fdai_domain_core::subscription_security_shield::m365_audit_detector::is_m365_audit_headers;

/// Detected logical security plane for a log file/entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetectedLogPlane {
    EntraSignIn,
    M365Audit,
    ArmActivity,
    CustomLog,
}

impl DetectedLogPlane {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EntraSignIn => "entra_signin",
            Self::M365Audit => "m365_audit",
            Self::ArmActivity => "arm_activity",
            Self::CustomLog => "custom_log",
        }
    }
}

/// Optional user-supplied column mapping for unknown/custom third-party logs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomColumnMap {
    pub ts_col: Option<String>,
    pub actor_col: Option<String>,
    pub ip_col: Option<String>,
    pub severity_col: Option<String>,
}

/// Live progress tracker writing throttled status lines to stderr.
pub struct StreamProgress {
    started: Instant,
    last_print: Instant,
    pub rows_seen: u64,
    pub bytes_read: u64,
    quiet: bool,
}

impl StreamProgress {
    #[must_use]
    pub fn new(quiet: bool) -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last_print: now,
            rows_seen: 0,
            bytes_read: 0,
            quiet,
        }
    }

    pub fn tick(&mut self, add_rows: u64, add_bytes: u64, current_entry: &str) {
        self.rows_seen = self.rows_seen.saturating_add(add_rows);
        self.bytes_read = self.bytes_read.saturating_add(add_bytes);
        if self.quiet || !self.rows_seen.is_multiple_of(50_000) {
            return;
        }
        if self.last_print.elapsed().as_millis() >= 1_000 {
            let secs = self.started.elapsed().as_secs_f64().max(0.001);
            let mb = (self.bytes_read as f64) / (1024.0 * 1024.0);
            let mb_s = mb / secs;
            eprintln!(
                "[fdai-log] progress: {} rows | {:.1} MiB ({:.1} MiB/s) | entry={current_entry}",
                self.rows_seen, mb, mb_s
            );
            self.last_print = Instant::now();
        }
    }
}

/// Expand input paths (files and/or directories) into a sorted, deduplicated file list.
pub fn expand_input_paths(inputs: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in inputs {
        if p.as_os_str() == "-" {
            out.push(p.clone());
            continue;
        }
        let meta = fs::metadata(p).map_err(|e| format!("cannot read input `{}`: {e}", p.display()))?;
        if meta.is_file() {
            out.push(p.clone());
        } else if meta.is_dir() {
            collect_dir_files(p, &mut out, 0)?;
        }
    }
    out.sort();
    out.dedup();
    if out.is_empty() {
        return Err(String::from("no readable log files found in input paths"));
    }
    Ok(out)
}

fn collect_dir_files(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) -> Result<(), String> {
    if depth > 8 {
        return Ok(());
    }
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("failed to list directory `{}`: {e}", dir.display()))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| format!("dir read error: {e}"))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.ends_with(".fdai-idx.json") || is_skipped_non_log_entry(&name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_dir_files(&path, out, depth + 1)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Returns true for non-log archive metadata, OS sidecars, and incomplete partial transfers
/// that should be skipped cleanly during directory, TAR, and ZIP streaming.
#[must_use]
pub fn is_skipped_non_log_entry(path_or_name: &str) -> bool {
    let norm = path_or_name.replace('\\', "/");
    let low = norm.to_ascii_lowercase();
    if low.starts_with("__macosx/") || low.contains("/__macosx/") {
        return true;
    }
    let base = low.rsplit('/').next().unwrap_or(&low);
    if base.is_empty()
        || base.starts_with("._")
        || matches!(
            base,
            ".ds_store"
                | "thumbs.db"
                | "desktop.ini"
                | "readme"
                | "readme.txt"
                | "readme.md"
                | "manifest.csv"
                | "manifest.json"
                | "checksums.txt"
                | "sha256sums.txt"
        )
    {
        return true;
    }
    base.ends_with(".part")
        || base.ends_with(".crdownload")
        || base.ends_with(".tmp")
        || base.ends_with(".partial")
        || base.ends_with(".download")
        || base.ends_with(".fdai-idx.json")
}

#[must_use]
pub fn is_entra_signin_headers(headers: &[String]) -> bool {
    if headers.iter().any(|h| {
        h.trim()
            .trim_start_matches('\u{feff}')
            .eq_ignore_ascii_case("auditdata")
    }) {
        return false;
    }
    let mut hits = 0_usize;
    let mut has_strong = false;
    for h in headers {
        let low = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
        match low.as_str() {
            "status.errorcode"
            | "riskeventtypes_v2"
            | "risklevelduringsignin"
            | "conditionalaccessstatus"
            | "sign-in error code"
            | "riskstate"
            | "resulttype"
            | "errorcode"
            | "logontype"
            | "endpointcall"
            | "serviceprincipalcredentialkeyid"
            | "managedidentitytype" => {
                has_strong = true;
                hits += 1;
            }
            "userprincipalname"
            | "accountupn"
            | "ipaddress"
            | "createddatetime"
            | "clientappused"
            | "location.countryorregion"
            | "location.geocoordinates.latitude"
            | "devicedetail.ismanaged"
            | "date (utc)"
            | "ip address"
            | "serviceprincipalid"
            | "serviceprincipalname"
            | "resourcetenantid"
            | "hometenantid" => {
                hits += 1;
            }
            _ => {}
        }
    }
    has_strong && hits >= 2
}

#[must_use]
pub fn detect_plane_from_json_value(v: &Value) -> DetectedLogPlane {
    let Some(obj) = v.as_object() else {
        return DetectedLogPlane::CustomLog;
    };
    let keys: Vec<String> = obj.keys().cloned().collect();
    if v.pointer("/status/errorCode").is_some()
        || (v.get("ErrorCode").is_some()
            && (v.get("AccountUpn").is_some()
                || v.get("LogonType").is_some()
                || v.get("EndpointCall").is_some()))
        || is_entra_signin_headers(&keys)
    {
        return DetectedLogPlane::EntraSignIn;
    }
    if v.get("auditData").is_some()
        || v.get("AuditData").is_some()
        || (v.get("Workload").is_some() && v.get("Operation").is_some())
        || (v.get("activityDisplayName").is_some()
            && (v.get("activityDateTime").is_some()
                || v.get("initiatedBy").is_some()
                || v.get("loggedByService").is_some()))
        || (v.get("OperationName").is_some()
            && (v.get("InitiatedBy").is_some()
                || v.get("TargetResources").is_some()
                || v.get("LoggedByService").is_some()
                || v.get("AADOperationType").is_some()))
        || v.get("Type")
            .and_then(Value::as_str)
            .is_some_and(|t| t.eq_ignore_ascii_case("AuditLogs"))
        || is_m365_audit_headers(&keys)
    {
        return DetectedLogPlane::M365Audit;
    }
    if (v.get("operationName").is_some() || v.get("OperationNameValue").is_some())
        && (v.get("resourceId").is_some()
            || v.get("_ResourceId").is_some()
            || v.get("subscriptionId").is_some())
    {
        return DetectedLogPlane::ArmActivity;
    }
    DetectedLogPlane::CustomLog
}

#[must_use]
pub fn detect_plane_from_csv_headers(headers: &[String]) -> DetectedLogPlane {
    if is_entra_signin_headers(headers) {
        DetectedLogPlane::EntraSignIn
    } else if is_m365_audit_headers(headers) {
        DetectedLogPlane::M365Audit
    } else {
        let has_op = headers
            .iter()
            .any(|h| h.eq_ignore_ascii_case("operationname") || h.eq_ignore_ascii_case("operationnamevalue"));
        let has_res = headers
            .iter()
            .any(|h| h.eq_ignore_ascii_case("resourceid") || h.eq_ignore_ascii_case("_resourceid"));
        if has_op && has_res {
            DetectedLogPlane::ArmActivity
        } else {
            DetectedLogPlane::CustomLog
        }
    }
}

/// Dispatch each logical stream entry `(entry_id, logical_filename, reader)` from a physical path.
/// Supports raw text/CSV/JSON/JSONL, `.gz`, `.tar`, `.tar.gz`/`.tgz`, `.zip`, and `-` (stdin).
pub fn visit_path_streams<F>(path: &Path, mut on_stream: F) -> Result<(), String>
where
    F: FnMut(&str, &str, &mut dyn BufRead) -> Result<(), String>,
{
    if path.as_os_str() == "-" {
        let stdin = std::io::stdin();
        let mut reader = BufReader::with_capacity(256 * 1024, stdin.lock());
        return on_stream("stdin", "stdin.jsonl", &mut reader);
    }

    let name_low = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let entry_id = path.to_string_lossy().to_string();

    if name_low.ends_with(".zst") || name_low.ends_with(".zstd") {
        return Err(format!(
            "zstd stream `{}`: pipe via `zstdcat \"{}\" | fdai-log analyze - ...`",
            path.display(),
            path.display()
        ));
    }
    if name_low.ends_with(".bz2") || name_low.ends_with(".xz") {
        return Err(format!(
            "compressed stream `{}`: pipe via `bzcat`/`xzcat` into `fdai-log analyze - ...`",
            path.display()
        ));
    }

    if name_low.ends_with(".tar.gz") || name_low.ends_with(".tgz") {
        let file = File::open(path)
            .map_err(|e| format!("failed to open `{}`: {e}", path.display()))?;
        let gz = MultiGzDecoder::new(BufReader::with_capacity(256 * 1024, file));
        return visit_tar_stream(&entry_id, gz, &mut on_stream);
    }
    if name_low.ends_with(".tar") {
        let file = File::open(path)
            .map_err(|e| format!("failed to open `{}`: {e}", path.display()))?;
        return visit_tar_stream(&entry_id, BufReader::with_capacity(256 * 1024, file), &mut on_stream);
    }
    if name_low.ends_with(".zip") {
        return visit_zip_archive(path, &entry_id, &mut on_stream);
    }
    if name_low.ends_with(".gz") || name_low.ends_with(".gzip") {
        let file = File::open(path)
            .map_err(|e| format!("failed to open `{}`: {e}", path.display()))?;
        let gz = MultiGzDecoder::new(BufReader::with_capacity(256 * 1024, file));
        let mut br = BufReader::with_capacity(256 * 1024, gz);
        let logical = name_low
            .strip_suffix(".gz")
            .or_else(|| name_low.strip_suffix(".gzip"))
            .unwrap_or(&name_low);
        return on_stream(&entry_id, logical, &mut br);
    }

    let file = File::open(path).map_err(|e| format!("failed to open `{}`: {e}", path.display()))?;
    let mut br = BufReader::with_capacity(256 * 1024, file);
    on_stream(&entry_id, &name_low, &mut br)
}

/// Maximum bytes buffered for a single logical line (prevents OOM on malformed giant lines).
pub const MAX_SINGLE_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 100_000;

/// Lossy, bounded-memory line reader that survives invalid UTF-8 bytes (Windows-1252, EUC-KR, etc.)
/// without aborting multi-hundred-GB log scans.
pub fn read_line_lossy(
    reader: &mut dyn BufRead,
    raw_buf: &mut Vec<u8>,
    out: &mut String,
) -> Result<usize, String> {
    raw_buf.clear();
    out.clear();
    let mut total_read = 0_usize;
    loop {
        let avail = reader
            .fill_buf()
            .map_err(|e| format!("stream read error: {e}"))?;
        if avail.is_empty() {
            break;
        }
        if let Some(nl_pos) = avail.iter().position(|&b| b == b'\n') {
            let take = nl_pos + 1;
            let room = MAX_SINGLE_LINE_BYTES.saturating_sub(raw_buf.len());
            if room > 0 {
                let copy_len = take.min(room);
                raw_buf.extend_from_slice(&avail[..copy_len]);
            }
            reader.consume(take);
            total_read = total_read.saturating_add(take);
            break;
        }
        let avail_len = avail.len();
        let room = MAX_SINGLE_LINE_BYTES.saturating_sub(raw_buf.len());
        if room > 0 {
            let copy_len = avail_len.min(room);
            raw_buf.extend_from_slice(&avail[..copy_len]);
        }
        reader.consume(avail_len);
        total_read = total_read.saturating_add(avail_len);
    }
    if total_read == 0 {
        return Ok(0);
    }
    out.push_str(&String::from_utf8_lossy(raw_buf));
    Ok(total_read)
}

/// Segment-aware archive member path sanitizer.
/// Allows relative `./foo/bar.jsonl` (standard `tar czf x.tar.gz .`) while rejecting `..` traversal,
/// absolute paths, Windows drive prefixes, NUL bytes, and hidden macOS AppleDouble (`._*`) entries.
#[must_use]
pub fn sanitize_archive_member_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.starts_with('/') {
        return None;
    }
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        return None;
    }
    let mut clean_parts: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        clean_parts.push(seg);
    }
    let last = *clean_parts.last()?;
    if last.starts_with("._") || clean_parts.contains(&"__MACOSX") {
        return None;
    }
    Some(clean_parts.join("/"))
}

/// Parse TAR member size supporting both USTAR octal (<=8 GiB) and GNU base-256 (>8 GiB).
#[must_use]
pub fn parse_tar_size(field: &[u8]) -> u64 {
    if field.is_empty() {
        return 0;
    }
    if field[0] & 0x80 != 0 {
        // GNU base-256 big-endian binary encoding (supports multi-terabyte TAR members).
        let mut acc = u64::from(field[0] & 0x7f);
        for &b in &field[1..] {
            acc = acc.saturating_mul(256).saturating_add(u64::from(b));
        }
        return acc;
    }
    let size_str = String::from_utf8_lossy(field);
    let size_clean = size_str.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    u64::from_str_radix(size_clean, 8).unwrap_or(0)
}

fn parse_pax_records(data: &[u8], out_path: &mut Option<String>, out_size: &mut Option<u64>) {
    let text = String::from_utf8_lossy(data);
    for line in text.lines() {
        let Some((_, kv)) = line.split_once(' ') else {
            continue;
        };
        if let Some(p) = kv.strip_prefix("path=") {
            *out_path = Some(p.trim_end_matches('\0').to_string());
        } else if let Some(s) = kv.strip_prefix("size=") {
            if let Ok(n) = s.trim().parse::<u64>() {
                *out_size = Some(n);
            }
        }
    }
}

/// Pure-Rust USTAR/GNU/PAX streaming TAR reader (supports >8 GiB members, `./` paths, and long names).
fn visit_tar_stream<R, F>(archive_id: &str, mut reader: R, on_stream: &mut F) -> Result<(), String>
where
    R: Read,
    F: FnMut(&str, &str, &mut dyn BufRead) -> Result<(), String>,
{
    let mut hdr = [0u8; 512];
    let mut next_pax_path: Option<String> = None;
    let mut next_pax_size: Option<u64> = None;
    let mut next_gnu_longname: Option<String> = None;
    let mut entries_seen = 0_usize;

    loop {
        if !read_exact_or_eof(&mut reader, &mut hdr)? {
            break;
        }
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&hdr[..name_end]).trim().to_string();
        let prefix_end = hdr[345..500].iter().position(|&b| b == 0).unwrap_or(155);
        let prefix = String::from_utf8_lossy(&hdr[345..345 + prefix_end])
            .trim()
            .to_string();
        let ustar_name = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let typeflag = hdr[156];
        let raw_size = parse_tar_size(&hdr[124..136]);

        // PAX extended header (`x` / `g`) or GNU LongName (`L`)
        if typeflag == b'x' || typeflag == b'g' || typeflag == b'L' {
            let capped = raw_size.min(1024 * 1024) as usize;
            let mut meta = vec![0u8; capped];
            if capped > 0 {
                let _ = read_exact_or_eof(&mut reader, &mut meta)?;
            }
            if raw_size > capped as u64 {
                let mut extra = (&mut reader).take(raw_size - capped as u64);
                let _ = std::io::copy(&mut extra, &mut std::io::sink());
            }
            let pad = (512 - (raw_size % 512)) % 512;
            if pad > 0 {
                let mut skip = [0u8; 512];
                let _ = read_exact_or_eof(&mut reader, &mut skip[..pad as usize])?;
            }
            if typeflag == b'L' {
                let s = String::from_utf8_lossy(&meta)
                    .trim_end_matches('\0')
                    .trim()
                    .to_string();
                if !s.is_empty() {
                    next_gnu_longname = Some(s);
                }
            } else {
                parse_pax_records(&meta, &mut next_pax_path, &mut next_pax_size);
            }
            continue;
        }

        let full_name = next_pax_path
            .take()
            .or_else(|| next_gnu_longname.take())
            .unwrap_or(ustar_name);
        let size = next_pax_size.take().unwrap_or(raw_size);
        let pad = (512 - (size % 512)) % 512;

        let is_regular = typeflag == 0 || typeflag == b'0';
        if is_regular && size > 0 {
            if let Some(clean_name) = sanitize_archive_member_path(&full_name)
                .filter(|name| !is_skipped_non_log_entry(name))
            {
                entries_seen = entries_seen.saturating_add(1);
                if entries_seen > MAX_ARCHIVE_ENTRIES {
                    return Err(String::from("TAR archive exceeded safety entry ceiling"));
                }
                let member_id = format!("{archive_id}::{clean_name}");
                let low = clean_name.to_ascii_lowercase();
                let mut limited = (&mut reader).take(size);
                if low.ends_with(".gz") || low.ends_with(".gzip") {
                    let gz = MultiGzDecoder::new(&mut limited);
                    let mut br = BufReader::with_capacity(128 * 1024, gz);
                    let logical = low
                        .strip_suffix(".gz")
                        .or_else(|| low.strip_suffix(".gzip"))
                        .unwrap_or(&low);
                    on_stream(&member_id, logical, &mut br)?;
                } else {
                    let mut br = BufReader::with_capacity(128 * 1024, &mut limited);
                    on_stream(&member_id, &low, &mut br)?;
                }
                // Drain any unread remainder of the member before skipping padding.
                let _ = std::io::copy(&mut limited, &mut std::io::sink());
            } else {
                let mut limited = (&mut reader).take(size);
                let _ = std::io::copy(&mut limited, &mut std::io::sink());
            }
        } else if size > 0 {
            let mut limited = (&mut reader).take(size);
            let _ = std::io::copy(&mut limited, &mut std::io::sink());
        }

        if pad > 0 {
            let mut skip = [0u8; 512];
            let _ = read_exact_or_eof(&mut reader, &mut skip[..pad as usize])?;
        }
    }
    Ok(())
}

fn read_exact_or_eof<R: Read>(r: &mut R, buf: &mut [u8]) -> Result<bool, String> {
    let mut filled = 0_usize;
    while filled < buf.len() {
        let n = r
            .read(&mut buf[filled..])
            .map_err(|e| format!("stream read error: {e}"))?;
        if n == 0 {
            return Ok(false);
        }
        filled += n;
    }
    Ok(true)
}

fn read_le_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_le_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_le_u64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn resolve_zip64_entry_fields(
    extra: &[u8],
    uncomp32: u32,
    comp32: u32,
    local_off32: u32,
) -> (u64, u64) {
    let mut comp_size = u64::from(comp32);
    let mut local_off = u64::from(local_off32);
    let need_uncomp = uncomp32 == u32::MAX;
    let need_comp = comp32 == u32::MAX;
    let need_off = local_off32 == u32::MAX;
    if !need_uncomp && !need_comp && !need_off {
        return (comp_size, local_off);
    }
    let mut cur = 0_usize;
    while cur + 4 <= extra.len() {
        let header_id = read_le_u16(extra, cur).unwrap_or(0);
        let data_len = usize::from(read_le_u16(extra, cur + 2).unwrap_or(0));
        let body_start = cur + 4;
        let Some(body) = extra.get(body_start..body_start.saturating_add(data_len)) else {
            break;
        };
        if header_id == 0x0001 {
            let mut off = 0_usize;
            if need_uncomp {
                off = off.saturating_add(8);
            }
            if need_comp {
                if let Some(v) = read_le_u64(body, off) {
                    comp_size = v;
                }
                off = off.saturating_add(8);
            }
            if need_off {
                if let Some(v) = read_le_u64(body, off) {
                    local_off = v;
                }
            }
            break;
        }
        cur = body_start.saturating_add(data_len);
    }
    (comp_size, local_off)
}

/// Pure-Rust streaming ZIP & ZIP64 reader via Central Directory (handles >4 GiB multi-hundred-GB zips
/// and nested `.gz` entries inside ZIP).
fn visit_zip_archive<F>(path: &Path, archive_id: &str, on_stream: &mut F) -> Result<(), String>
where
    F: FnMut(&str, &str, &mut dyn BufRead) -> Result<(), String>,
{
    let mut file = File::open(path).map_err(|e| format!("failed to open zip `{}`: {e}", path.display()))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("zip metadata error: {e}"))?
        .len();
    if file_len < 22 {
        return Err(String::from("zip archive is truncated"));
    }
    let tail_len = file_len.min(65_557) as usize;
    let tail_start = file_len - (tail_len as u64);
    file.seek(SeekFrom::Start(tail_start))
        .map_err(|e| format!("zip seek error: {e}"))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)
        .map_err(|e| format!("zip tail read error: {e}"))?;

    let mut eocd_off = None;
    let mut pos = tail.len().saturating_sub(22);
    loop {
        if read_le_u32(&tail, pos) == Some(0x0605_4b50) {
            eocd_off = Some(pos);
            break;
        }
        if pos == 0 {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd_off.ok_or_else(|| String::from("ZIP End-of-Central-Directory not found"))?;
    let mut cd_size = u64::from(read_le_u32(&tail, eocd + 12).ok_or("truncated zip cd_size")?);
    let mut cd_offset = u64::from(read_le_u32(&tail, eocd + 16).ok_or("truncated zip cd_offset")?);

    // ZIP64 End of Central Directory Locator (`0x07064b50`, 20 bytes immediately preceding EOCD).
    if (cd_size == u64::from(u32::MAX) || cd_offset == u64::from(u32::MAX)) && eocd >= 20 {
        let loc_off = eocd - 20;
        if read_le_u32(&tail, loc_off) == Some(0x0706_4b50) {
            let z64_eocd_off = read_le_u64(&tail, loc_off + 8)
                .ok_or("truncated ZIP64 EOCD locator offset")?;
            if z64_eocd_off.saturating_add(56) <= file_len {
                file.seek(SeekFrom::Start(z64_eocd_off))
                    .map_err(|e| format!("zip64 eocd seek error: {e}"))?;
                let mut z64 = [0u8; 56];
                file.read_exact(&mut z64)
                    .map_err(|e| format!("zip64 eocd read error: {e}"))?;
                if read_le_u32(&z64, 0) == Some(0x0606_4b50) {
                    cd_size = read_le_u64(&z64, 40).ok_or("truncated zip64 cd_size")?;
                    cd_offset = read_le_u64(&z64, 48).ok_or("truncated zip64 cd_offset")?;
                }
            }
        }
    }

    if cd_size > 128 * 1024 * 1024 || cd_offset.saturating_add(cd_size) > file_len {
        return Err(String::from("invalid ZIP Central Directory bounds"));
    }

    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|e| format!("zip cd seek error: {e}"))?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd)
        .map_err(|e| format!("zip cd read error: {e}"))?;

    let mut entries: Vec<(String, u16, u64, u64)> = Vec::new();
    let mut cursor = 0_usize;
    while cursor + 46 <= cd.len() {
        if read_le_u32(&cd, cursor) != Some(0x0201_4b50) {
            break;
        }
        let method = read_le_u16(&cd, cursor + 10).unwrap_or(0);
        let comp32 = read_le_u32(&cd, cursor + 20).unwrap_or(0);
        let uncomp32 = read_le_u32(&cd, cursor + 24).unwrap_or(0);
        let name_len = usize::from(read_le_u16(&cd, cursor + 28).unwrap_or(0));
        let extra_len = usize::from(read_le_u16(&cd, cursor + 30).unwrap_or(0));
        let comment_len = usize::from(read_le_u16(&cd, cursor + 32).unwrap_or(0));
        let local_off32 = read_le_u32(&cd, cursor + 42).unwrap_or(0);
        let name_start = cursor + 46;
        let extra_start = name_start.saturating_add(name_len);
        let Some(name_bytes) = cd.get(name_start..extra_start) else {
            break;
        };
        let extra_bytes = cd
            .get(extra_start..extra_start.saturating_add(extra_len))
            .unwrap_or(&[]);
        let (comp_size, local_off) =
            resolve_zip64_entry_fields(extra_bytes, uncomp32, comp32, local_off32);
        let raw_name = String::from_utf8_lossy(name_bytes).to_string();
        if !raw_name.ends_with('/') && comp_size > 0 {
            if let Some(clean_name) = sanitize_archive_member_path(&raw_name)
                .filter(|name| !is_skipped_non_log_entry(name))
            {
                if entries.len() >= MAX_ARCHIVE_ENTRIES {
                    return Err(String::from("ZIP archive exceeded safety entry ceiling"));
                }
                entries.push((clean_name, method, comp_size, local_off));
            }
        }
        cursor = extra_start
            .saturating_add(extra_len)
            .saturating_add(comment_len);
    }

    for (entry_name, method, comp_size, local_off) in entries {
        file.seek(SeekFrom::Start(local_off))
            .map_err(|e| format!("zip local seek error: {e}"))?;
        let mut lhdr = [0u8; 30];
        file.read_exact(&mut lhdr)
            .map_err(|e| format!("zip local hdr read error: {e}"))?;
        if read_le_u32(&lhdr, 0) != Some(0x0403_4b50) {
            continue;
        }
        let ln = u64::from(read_le_u16(&lhdr, 26).unwrap_or(0));
        let le = u64::from(read_le_u16(&lhdr, 28).unwrap_or(0));
        let data_start = local_off.saturating_add(30).saturating_add(ln).saturating_add(le);
        if data_start.saturating_add(comp_size) > file_len {
            continue;
        }
        file.seek(SeekFrom::Start(data_start))
            .map_err(|e| format!("zip entry data seek error: {e}"))?;
        let limited = (&mut file).take(comp_size);
        let member_id = format!("{archive_id}::{entry_name}");
        let low = entry_name.to_ascii_lowercase();
        let is_nested_gz = low.ends_with(".gz") || low.ends_with(".gzip");
        let logical = low
            .strip_suffix(".gz")
            .or_else(|| low.strip_suffix(".gzip"))
            .unwrap_or(&low);
        match method {
            0 => {
                if is_nested_gz {
                    let gz = MultiGzDecoder::new(limited);
                    let mut br = BufReader::with_capacity(128 * 1024, gz);
                    on_stream(&member_id, logical, &mut br)?;
                } else {
                    let mut br = BufReader::with_capacity(128 * 1024, limited);
                    on_stream(&member_id, &low, &mut br)?;
                }
            }
            8 => {
                let dec = DeflateDecoder::new(limited);
                if is_nested_gz {
                    let gz = MultiGzDecoder::new(dec);
                    let mut br = BufReader::with_capacity(128 * 1024, gz);
                    on_stream(&member_id, logical, &mut br)?;
                } else {
                    let mut br = BufReader::with_capacity(128 * 1024, dec);
                    on_stream(&member_id, &low, &mut br)?;
                }
            }
            _ => continue,
        }
    }
    Ok(())
}
