//! Forensic read-only streaming input reader for Windows & Linux.
//!
//! Key Windows DFIR guarantees:
//! - Never writes sidecar/index files into evidence directories.
//! - On Windows (`#[cfg(windows)]`), opens files with `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`
//!   so live active `.evtx`, IIS `.log`, and Exchange logs can be read without stopping services.
//! - Streams raw `.evtx`, XML, JSONL, W3C, CSV, UTF-16LE/BE text, `.gz`, `.tar`, `.tar.gz`, and `.zip`
//!   archives (including `.evtx` members inside `.zip`/`.tar.gz`) with bounded memory.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use flate2::read::{DeflateDecoder, MultiGzDecoder};
use flate2::Crc;

use crate::evtx_parser::{is_evtx_magic, stream_evtx_reader};
use crate::model::OnPremEvent;
use crate::parsers::TextStreamParser;

pub const MAX_SINGLE_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 100_000;

/// Metadata emitted per logical stream processed by [`stream_input_path`].
#[derive(Clone, Debug, Default)]
pub struct StreamSummary {
    pub entry_id: String,
    pub format: String,
    pub detected_version: String,
    pub events_seen: u64,
    pub parse_warnings: u64,
    pub recognized_headers: usize,
    pub unmapped_headers: Vec<String>,
    pub timestamps_parsed: u64,
    pub proxy_header_detected: bool,
    pub deduplicated: bool,
    /// Structural integrity facts for binary `.evtx` inputs (`None` for text formats).
    pub evtx_integrity: Option<crate::evtx_parser::EvtxIntegrity>,
}

/// Cross-file and archive-member content deduplication index.
/// Eliminates 2x double counting when extracted `.evtx` files sit alongside their original
/// `.evtx.zip` archives or copied duplicate files in the same evidence folder.
#[derive(Clone, Debug, Default)]
pub struct DedupIndex {
    pub seen_sha256: BTreeSet<String>,
    pub seen_crc_size: BTreeSet<(u32, u64)>,
}

impl DedupIndex {
    /// Register a plain file's `(sha256, crc32, size)` and return `true` if it is a duplicate.
    pub fn check_and_register_file(&mut self, sha256: &str, crc32: u32, size: u64) -> bool {
        if size == 0 || sha256 == "-" || sha256 == "stdin" {
            return false;
        }
        let is_dup_sha = !self.seen_sha256.insert(sha256.to_string());
        let is_dup_crc = crc32 != 0 && !self.seen_crc_size.insert((crc32, size));
        is_dup_sha || is_dup_crc
    }

    /// Check whether a ZIP archive member `(crc32, uncompressed_size)` was already processed
    /// (e.g. as an extracted sibling `.evtx` file or inside an earlier archive).
    pub fn check_and_register_zip_member(&mut self, crc32: u32, uncomp_size: u64) -> bool {
        if uncomp_size == 0 || crc32 == 0 {
            return false;
        }
        !self.seen_crc_size.insert((crc32, uncomp_size))
    }
}

/// Returns `true` when `path` is a compressed/container archive that should be scanned after
/// uncompressed sibling files so `.evtx` + `.evtx.zip` pairs deduplicate before decompression.
#[must_use]
pub fn is_archive_path(path: &Path) -> bool {
    let low = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    low.ends_with(".zip")
        || low.ends_with(".tar.gz")
        || low.ends_with(".tgz")
        || low.ends_with(".tar")
        || low.ends_with(".gz")
        || low.ends_with(".gzip")
}

/// Open a file strictly read-only, enabling full Windows sharing mode so active OS/IIS/Exchange
/// logs do not fail with `ERROR_SHARING_VIOLATION (os error 32)`.
pub fn open_forensic_readonly(path: &Path) -> Result<File, String> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ (1) | FILE_SHARE_WRITE (2) | FILE_SHARE_DELETE (4)
        opts.share_mode(0x7);
    }
    opts.open(path)
        .map_err(|e| format!("failed to open `{}` for read-only forensic scan: {e}", path.display()))
}

/// Discover default read-only Windows log directories for `--windows-preset <events|ad|exchange|iis|httperr|all>`.
#[must_use]
pub fn resolve_windows_preset_paths(preset: &str) -> Vec<PathBuf> {
    let tokens: Vec<String> = preset
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let want_all = tokens.iter().any(|t| t == "all");
    let want_events = want_all || tokens.iter().any(|t| matches!(t.as_str(), "events" | "windows" | "evtx"));
    let want_ad = want_all || tokens.iter().any(|t| matches!(t.as_str(), "ad" | "dc" | "adcs"));
    let want_iis = want_all || tokens.iter().any(|t| matches!(t.as_str(), "iis" | "web"));
    let want_httperr = want_all || want_iis || tokens.iter().any(|t| matches!(t.as_str(), "httperr" | "http"));
    let want_exchange = want_all || tokens.iter().any(|t| matches!(t.as_str(), "exchange" | "exch"));

    let sys_root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("WINDIR"))
        .unwrap_or_else(|_| String::from(r"C:\Windows"));
    let exch_root = std::env::var("ExchangeInstallPath")
        .unwrap_or_else(|_| String::from(r"C:\Program Files\Microsoft\Exchange Server\V15"));

    let mut candidates: Vec<PathBuf> = Vec::new();
    if want_events || want_ad {
        let winevt = PathBuf::from(&sys_root).join("System32").join("winevt").join("Logs");
        if want_events {
            candidates.push(winevt.clone());
        } else {
            for name in [
                "Security.evtx",
                "System.evtx",
                "Application.evtx",
                "Directory Service.evtx",
                "DNS Server.evtx",
                "AD FS%4Admin.evtx",
                "Microsoft-Windows-NTLM%4Operational.evtx",
                "Microsoft-Windows-WinRM%4Operational.evtx",
                "Microsoft-Windows-WMI-Activity%4Operational.evtx",
                "Microsoft-Windows-TerminalServices-RemoteConnectionManager%4Operational.evtx",
                "Microsoft-Windows-TerminalServices-LocalSessionManager%4Operational.evtx",
                "Microsoft-Windows-TerminalServices-RDPClient%4Operational.evtx",
                "Microsoft-Windows-PowerShell%4Operational.evtx",
                "Microsoft-Windows-Sysmon%4Operational.evtx",
                "Microsoft-Windows-TaskScheduler%4Operational.evtx",
                "Microsoft-Windows-Windows Defender%4Operational.evtx",
                "Microsoft-Windows-SMBServer%4Security.evtx",
                "Microsoft-Windows-SMBServer%4Audit.evtx",
                "Microsoft-Windows-Bits-Client%4Operational.evtx",
                "Microsoft-Windows-CodeIntegrity%4Operational.evtx",
            ] {
                candidates.push(winevt.join(name));
            }
        }
    }
    if want_iis || want_exchange {
        candidates.push(PathBuf::from(r"C:\inetpub\logs\LogFiles"));
    }
    if want_httperr || want_exchange {
        candidates.push(
            PathBuf::from(&sys_root)
                .join("System32")
                .join("LogFiles")
                .join("HTTPERR"),
        );
    }
    if want_exchange {
        let exch_log = PathBuf::from(&exch_root).join("Logging");
        for sub in [
            "HttpProxy",
            "CmdletInfra",
            "Ews",
            "Owa",
            "Ecp",
            "RpcHttp",
            "Autodiscover",
            "ActiveSync",
        ] {
            candidates.push(exch_log.join(sub));
        }
        let transport_logs = PathBuf::from(&exch_root)
            .join("TransportRoles")
            .join("Logs");
        candidates.push(transport_logs.join("MessageTracking"));
        candidates.push(transport_logs.join("FrontEnd").join("ProtocolLog"));
        candidates.push(transport_logs.join("Hub").join("ProtocolLog"));
    }

    let mut existing: Vec<PathBuf> = candidates.into_iter().filter(|p| p.exists()).collect();
    existing.sort();
    existing.dedup();
    existing
}

/// Expand input files and recursive directories (up to depth 10) into a sorted, deduplicated file list.
pub fn expand_input_paths(inputs: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let (files, warnings) = expand_input_paths_tolerant(inputs);
    if files.is_empty() {
        if let Some(first_warn) = warnings.first() {
            return Err(first_warn.clone());
        }
        return Err(String::from("no readable log files found in input paths"));
    }
    Ok(files)
}

/// Fault-tolerant input path expansion that NEVER aborts on unreadable subdirectories, broken
/// symlinks, or partially missing paths. Collects non-fatal warnings so analysis always continues.
#[must_use]
pub fn expand_input_paths_tolerant(inputs: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    for p in inputs {
        if p.as_os_str() == "-" {
            out.push(p.clone());
            continue;
        }
        match fs::metadata(p) {
            Ok(meta) => {
                if meta.is_file() {
                    out.push(p.clone());
                } else if meta.is_dir() {
                    collect_dir_files_tolerant(p, &mut out, &mut warnings, 0, false);
                }
            }
            Err(e) => {
                warnings.push(format!("cannot access input path `{}`: {e}", p.display()));
            }
        }
    }
    out.sort();
    out.dedup();
    (out, warnings)
}

/// Auto-discover analyzable log files inside `dir` (typically the directory containing
/// `fdai-log-win.exe`). Ignores binaries, existing reports, VCS/build directories, and unrelated
/// office/media files so double-clicking the executable in any folder stays fast and safe.
#[must_use]
pub fn discover_logs_in_dir(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    collect_dir_files_tolerant(dir, &mut out, &mut warnings, 0, true);
    out.sort();
    out.dedup();
    out
}

/// Compute SHA-256 hex digest, IEEE CRC-32, and byte length in a single streaming read.
/// Never fails: returns `("-", 0, 0)` if the path is stdin or temporarily unreadable.
#[must_use]
pub fn compute_file_hashes(path: &Path) -> (String, u32, u64) {
    compute_file_hashes_with_progress(path, None)
}

/// Same as [`compute_file_hashes`], using a 1 MiB read buffer and incrementing `bytes_counter`
/// as chunks are read so callers can render live hashing progress on multi-GB archives.
#[must_use]
pub fn compute_file_hashes_with_progress(
    path: &Path,
    bytes_counter: Option<&AtomicU64>,
) -> (String, u32, u64) {
    if path.as_os_str() == "-" {
        return (String::from("stdin"), 0, 0);
    }
    let Ok(mut file) = open_forensic_readonly(path) else {
        return (String::from("-"), 0, 0);
    };
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut crc = Crc::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut total: u64 = 0;
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                ctx.update(&buf[..n]);
                crc.update(&buf[..n]);
                total = total.saturating_add(n as u64);
                if let Some(counter) = bytes_counter {
                    counter.fetch_add(n as u64, Ordering::Relaxed);
                }
            }
            Err(_) => return (String::from("-"), 0, total),
        }
    }
    let digest = ctx.finish();
    let mut hex = String::with_capacity(64);
    for b in digest.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    (hex, crc.sum(), total)
}

/// Compute SHA-256 hex digest and byte length for a physical file using forensic share-mode read.
/// Never fails: returns `("-", 0)` if the path is stdin or temporarily unreadable.
#[must_use]
pub fn compute_file_sha256(path: &Path) -> (String, u64) {
    let (hex, _crc, len) = compute_file_hashes(path);
    (hex, len)
}

fn collect_dir_files_tolerant(
    dir: &Path,
    out: &mut Vec<PathBuf>,
    warnings: &mut Vec<String>,
    depth: usize,
    auto_discovery_mode: bool,
) {
    if depth > 10 {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            warnings.push(format!("skipped unreadable directory `{}`: {e}", dir.display()));
            return;
        }
    };
    for entry_res in entries {
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if is_skipped_non_log_entry(&name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let low = name.to_ascii_lowercase();
            if matches!(low.as_str(), ".git" | "node_modules" | "target" | ".venv" | "__pycache__") {
                continue;
            }
            collect_dir_files_tolerant(&path, out, warnings, depth + 1, auto_discovery_mode);
        } else if meta.is_file() {
            if auto_discovery_mode && !is_likely_log_file_for_auto_discovery(&path) {
                continue;
            }
            out.push(path);
        }
    }
}

/// Heuristic filter used ONLY when auto-discovering logs inside `fdai-log-win.exe`'s own folder.
#[must_use]
pub fn is_likely_log_file_for_auto_discovery(path: &Path) -> bool {
    let base = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if base.is_empty() || base.starts_with("fdai-log-win") {
        return false;
    }
    // Common Windows, IIS, HTTPERR, Exchange, Linux, DB, Firewall, and archive log extensions
    const EXTENSIONS: &[&str] = &[
        ".evtx", ".log", ".csv", ".xml", ".json", ".jsonl", ".ndjson", ".txt", ".gz", ".tgz",
        ".tar", ".zip", ".cef", ".leef", ".syslog", ".audit", ".err", ".out", ".tsv", ".evt",
    ];
    if EXTENSIONS.iter().any(|ext| base.ends_with(ext)) {
        return true;
    }
    // Extensionless or rotated Linux / DB / ESXi log names (e.g., `secure`, `syslog`, `auth.log.1`)
    const KNOWN_PREFIXES: &[&str] = &[
        "auth.log",
        "secure",
        "syslog",
        "messages",
        "audit.log",
        "cron",
        "kern.log",
        "daemon.log",
        "vobd",
        "hostd",
        "shell.log",
        "errorlog",
        "httperr",
        "u_ex",
        "ex",
        "postgresql",
        "mysqld",
        "mariadb",
        "access.log",
        "error.log",
    ];
    KNOWN_PREFIXES.iter().any(|p| base.starts_with(p))
}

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
        || base.starts_with("fdai-log-win-report")
        || matches!(
            base,
            ".ds_store"
                | "thumbs.db"
                | "desktop.ini"
                | "readme"
                | "readme.txt"
                | "readme.md"
                | "checksums.txt"
                | "sha256sums.txt"
                | "fdai-log-win.exe"
                | "fdai-log-win"
        )
    {
        return true;
    }
    base.ends_with(".part")
        || base.ends_with(".crdownload")
        || base.ends_with(".tmp")
        || base.ends_with(".fdai-idx.json")
        || base.ends_with(".xlsx")
        || base.ends_with(".xls")
        || base.ends_with(".pdf")
        || base.ends_with(".docx")
        || base.ends_with(".pptx")
        || base.ends_with(".png")
        || base.ends_with(".jpg")
        || base.ends_with(".jpeg")
        || base.ends_with(".gif")
        || base.ends_with(".ico")
        || base.ends_with(".svg")
        || base.ends_with(".mp4")
        || base.ends_with(".mov")
        || base.ends_with(".exe")
        || base.ends_with(".dll")
        || base.ends_with(".pdb")
        || base.ends_with(".msi")
        || base.ends_with(".sys")
        || base.ends_with(".so")
        || base.ends_with(".dylib")
}

/// Stream all events from a physical path (file, archive, or `-` stdin), invoking `on_event` per
/// parsed [`OnPremEvent`] and returning per-stream coverage summaries.
pub fn stream_input_path<F>(
    path: &Path,
    on_event: F,
) -> Result<Vec<StreamSummary>, String>
where
    F: FnMut(OnPremEvent),
{
    stream_input_path_dedup(path, None, on_event)
}

/// Stream all events from a physical path while skipping archive members whose `(crc32, size)`
/// was already processed via an extracted sibling file or earlier archive.
pub fn stream_input_path_dedup<F>(
    path: &Path,
    dedup: Option<&mut DedupIndex>,
    on_event: F,
) -> Result<Vec<StreamSummary>, String>
where
    F: FnMut(OnPremEvent),
{
    stream_input_path_dedup_with_progress(path, dedup, None, on_event)
}

/// Same as [`stream_input_path_dedup`], invoking `on_member(current, total, member_name)`
/// before each archive member is streamed so CLI callers can report inner-archive progress.
pub fn stream_input_path_dedup_with_progress<F>(
    path: &Path,
    dedup: Option<&mut DedupIndex>,
    mut on_member: Option<&mut dyn FnMut(usize, usize, &str)>,
    mut on_event: F,
) -> Result<Vec<StreamSummary>, String>
where
    F: FnMut(OnPremEvent),
{
    let mut summaries = Vec::new();
    if path.as_os_str() == "-" {
        let stdin = std::io::stdin();
        let mut br = BufReader::with_capacity(256 * 1024, stdin.lock());
        let sum = stream_leaf_reader("stdin", "stdin.log", &mut br, &mut on_event)?;
        summaries.push(sum);
        return Ok(summaries);
    }

    let name_low = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let entry_id = path.to_string_lossy().to_string();

    if name_low.ends_with(".tar.gz") || name_low.ends_with(".tgz") {
        let file = open_forensic_readonly(path)?;
        let gz = MultiGzDecoder::new(BufReader::with_capacity(256 * 1024, file));
        let mut idx = 0usize;
        visit_tar_stream(&entry_id, gz, &mut |eid, logical, r| {
            idx += 1;
            if let Some(cb) = on_member.as_deref_mut() {
                cb(idx, 0, logical);
            }
            let sum = stream_leaf_reader(eid, logical, r, &mut on_event)?;
            summaries.push(sum);
            Ok(())
        })?;
        return Ok(summaries);
    }
    if name_low.ends_with(".tar") {
        let file = open_forensic_readonly(path)?;
        let br = BufReader::with_capacity(256 * 1024, file);
        let mut idx = 0usize;
        visit_tar_stream(&entry_id, br, &mut |eid, logical, r| {
            idx += 1;
            if let Some(cb) = on_member.as_deref_mut() {
                cb(idx, 0, logical);
            }
            let sum = stream_leaf_reader(eid, logical, r, &mut on_event)?;
            summaries.push(sum);
            Ok(())
        })?;
        return Ok(summaries);
    }
    if name_low.ends_with(".zip") {
        let mut dedup_summaries = Vec::new();
        visit_zip_archive(
            path,
            &entry_id,
            dedup,
            &mut dedup_summaries,
            on_member,
            &mut |eid, logical, r| {
                let sum = stream_leaf_reader(eid, logical, r, &mut on_event)?;
                summaries.push(sum);
                Ok(())
            },
        )?;
        summaries.extend(dedup_summaries);
        return Ok(summaries);
    }
    if name_low.ends_with(".gz") || name_low.ends_with(".gzip") {
        let file = open_forensic_readonly(path)?;
        let gz = MultiGzDecoder::new(BufReader::with_capacity(256 * 1024, file));
        let mut br = BufReader::with_capacity(256 * 1024, gz);
        let logical = name_low
            .strip_suffix(".gz")
            .or_else(|| name_low.strip_suffix(".gzip"))
            .unwrap_or(&name_low);
        let sum = stream_leaf_reader(&entry_id, logical, &mut br, &mut on_event)?;
        summaries.push(sum);
        return Ok(summaries);
    }

    let file = open_forensic_readonly(path)?;
    let mut br = BufReader::with_capacity(256 * 1024, file);
    let sum = stream_leaf_reader(&entry_id, &name_low, &mut br, &mut on_event)?;
    summaries.push(sum);
    Ok(summaries)
}

/// Inspect magic bytes of a buffered leaf stream and route either to the binary `.evtx` parser
/// or to the encoding-aware text/XML/JSONL/W3C/CSV parser.
fn stream_leaf_reader<F>(
    entry_id: &str,
    logical_name: &str,
    reader: &mut dyn BufRead,
    on_event: &mut F,
) -> Result<StreamSummary, String>
where
    F: FnMut(OnPremEvent),
{
    let peek = reader
        .fill_buf()
        .map_err(|e| format!("failed to inspect stream `{entry_id}`: {e}"))?;
    if peek.is_empty() {
        return Ok(StreamSummary {
            entry_id: entry_id.to_string(),
            format: String::from("empty"),
            ..StreamSummary::default()
        });
    }

    // Binary Windows Event Log (`.evtx`) detection by magic bytes (`ElfFile\0`).
    if is_evtx_magic(peek) {
        let mut count = 0u64;
        let mut ts_ok = 0u64;
        let stats = stream_evtx_reader(reader, entry_id, |ev| {
            count = count.saturating_add(1);
            if ev.timestamp_ms > 0 {
                ts_ok = ts_ok.saturating_add(1);
            }
            on_event(ev);
        })?;
        return Ok(StreamSummary {
            entry_id: entry_id.to_string(),
            format: String::from("evtx_binary"),
            detected_version: String::from("Windows EVTX BinXML (Vista/2008~2025)"),
            events_seen: count,
            parse_warnings: stats.parse_warnings,
            recognized_headers: 0,
            unmapped_headers: Vec::new(),
            timestamps_parsed: ts_ok,
            proxy_header_detected: false,
            deduplicated: false,
            evtx_integrity: Some(stats.integrity),
        });
    }

    // Detect UTF-16LE / UTF-16BE BOM (common on PowerShell exports and Windows XML/CSV).
    let encoding = detect_text_encoding(peek);
    match encoding {
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            stream_utf16_text(entry_id, logical_name, reader, encoding, on_event)
        }
        TextEncoding::Utf8OrAnsi => stream_utf8_lossy_text(entry_id, logical_name, reader, on_event),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextEncoding {
    Utf8OrAnsi,
    Utf16Le,
    Utf16Be,
}

fn detect_text_encoding(prefix: &[u8]) -> TextEncoding {
    if prefix.len() >= 2 {
        if prefix[0] == 0xff && prefix[1] == 0xfe {
            return TextEncoding::Utf16Le;
        }
        if prefix[0] == 0xfe && prefix[1] == 0xff {
            return TextEncoding::Utf16Be;
        }
        // Heuristic for BOM-less UTF-16LE ASCII text (e.g. `<` `0x00` `E` `0x00`)
        if prefix.len() >= 8
            && prefix[0].is_ascii_graphic()
            && prefix[1] == 0x00
            && prefix[2].is_ascii_graphic()
            && prefix[3] == 0x00
        {
            return TextEncoding::Utf16Le;
        }
    }
    TextEncoding::Utf8OrAnsi
}

fn stream_utf8_lossy_text<F>(
    entry_id: &str,
    logical_name: &str,
    reader: &mut dyn BufRead,
    on_event: &mut F,
) -> Result<StreamSummary, String>
where
    F: FnMut(OnPremEvent),
{
    let mut parser = TextStreamParser::new(entry_id, logical_name);
    let mut raw_buf = Vec::with_capacity(4096);
    let mut line = String::with_capacity(4096);
    let mut events_seen = 0u64;
    let mut timestamps_parsed = 0u64;

    loop {
        let n = read_line_lossy(reader, &mut raw_buf, &mut line)?;
        if n == 0 {
            break;
        }
        for ev in parser.feed_line(&line) {
            events_seen = events_seen.saturating_add(1);
            if ev.timestamp_ms > 0 {
                timestamps_parsed = timestamps_parsed.saturating_add(1);
            }
            on_event(ev);
        }
    }
    for ev in parser.flush() {
        events_seen = events_seen.saturating_add(1);
        if ev.timestamp_ms > 0 {
            timestamps_parsed = timestamps_parsed.saturating_add(1);
        }
        on_event(ev);
    }

    Ok(StreamSummary {
        entry_id: entry_id.to_string(),
        format: parser.format.as_str().to_string(),
        detected_version: parser.detected_version(),
        events_seen,
        parse_warnings: parser.parse_warnings,
        recognized_headers: parser.recognized_headers,
        unmapped_headers: parser.unmapped_headers.clone(),
        timestamps_parsed,
        proxy_header_detected: parser.proxy_header_detected,
        deduplicated: false,
        evtx_integrity: None,
    })
}

fn stream_utf16_text<F>(
    entry_id: &str,
    logical_name: &str,
    reader: &mut dyn BufRead,
    enc: TextEncoding,
    on_event: &mut F,
) -> Result<StreamSummary, String>
where
    F: FnMut(OnPremEvent),
{
    let mut parser = TextStreamParser::new(entry_id, logical_name);
    let mut buf = [0u8; 64 * 1024];
    let mut carry: Option<u8> = None;
    let mut first_chunk = true;
    let mut line_u16: Vec<u16> = Vec::with_capacity(2048);
    let mut events_seen = 0u64;
    let mut timestamps_parsed = 0u64;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("UTF-16 stream read error on `{entry_id}`: {e}"))?;
        if n == 0 {
            break;
        }
        let mut slice = &buf[..n];
        if first_chunk {
            first_chunk = false;
            if slice.len() >= 2
                && ((slice[0] == 0xff && slice[1] == 0xfe) || (slice[0] == 0xfe && slice[1] == 0xff))
            {
                slice = &slice[2..];
            }
        }
        let mut idx = 0usize;
        if let Some(prev) = carry.take() {
            if let Some(&second) = slice.first() {
                let code = match enc {
                    TextEncoding::Utf16Le => u16::from_le_bytes([prev, second]),
                    _ => u16::from_be_bytes([prev, second]),
                };
                push_utf16_code(
                    code,
                    &mut line_u16,
                    &mut parser,
                    &mut events_seen,
                    &mut timestamps_parsed,
                    on_event,
                );
                idx = 1;
            }
        }
        while idx + 1 < slice.len() {
            let code = match enc {
                TextEncoding::Utf16Le => u16::from_le_bytes([slice[idx], slice[idx + 1]]),
                _ => u16::from_be_bytes([slice[idx], slice[idx + 1]]),
            };
            push_utf16_code(
                code,
                &mut line_u16,
                &mut parser,
                &mut events_seen,
                &mut timestamps_parsed,
                on_event,
            );
            idx += 2;
        }
        if idx < slice.len() {
            carry = Some(slice[idx]);
        }
    }
    if !line_u16.is_empty() {
        let s = String::from_utf16_lossy(&line_u16);
        for ev in parser.feed_line(&s) {
            events_seen = events_seen.saturating_add(1);
            if ev.timestamp_ms > 0 {
                timestamps_parsed = timestamps_parsed.saturating_add(1);
            }
            on_event(ev);
        }
    }
    for ev in parser.flush() {
        events_seen = events_seen.saturating_add(1);
        if ev.timestamp_ms > 0 {
            timestamps_parsed = timestamps_parsed.saturating_add(1);
        }
        on_event(ev);
    }

    Ok(StreamSummary {
        entry_id: entry_id.to_string(),
        format: format!("{}_utf16", parser.format.as_str()),
        detected_version: parser.detected_version(),
        events_seen,
        parse_warnings: parser.parse_warnings,
        recognized_headers: parser.recognized_headers,
        unmapped_headers: parser.unmapped_headers.clone(),
        timestamps_parsed,
        proxy_header_detected: parser.proxy_header_detected,
        deduplicated: false,
        evtx_integrity: None,
    })
}

fn push_utf16_code<F>(
    code: u16,
    line_u16: &mut Vec<u16>,
    parser: &mut TextStreamParser,
    events_seen: &mut u64,
    timestamps_parsed: &mut u64,
    on_event: &mut F,
) where
    F: FnMut(OnPremEvent),
{
    if code == 0x000a {
        let s = String::from_utf16_lossy(line_u16);
        line_u16.clear();
        for ev in parser.feed_line(&s) {
            *events_seen = events_seen.saturating_add(1);
            if ev.timestamp_ms > 0 {
                *timestamps_parsed = timestamps_parsed.saturating_add(1);
            }
            on_event(ev);
        }
    } else if code != 0x000d && line_u16.len() < MAX_SINGLE_LINE_BYTES / 2 {
        line_u16.push(code);
    }
}

/// Lossy, bounded-memory UTF-8 / CP949 (Korean Windows ANSI) line reader.
pub fn read_line_lossy(
    reader: &mut dyn BufRead,
    raw_buf: &mut Vec<u8>,
    out: &mut String,
) -> Result<usize, String> {
    raw_buf.clear();
    out.clear();
    let mut total_read = 0usize;
    loop {
        let avail = reader
            .fill_buf()
            .map_err(|e| format!("stream read error: {e}"))?;
        if avail.is_empty() {
            break;
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            let room = MAX_SINGLE_LINE_BYTES.saturating_sub(raw_buf.len());
            if room > 0 {
                raw_buf.extend_from_slice(&avail[..take.min(room)]);
            }
            reader.consume(take);
            total_read += take;
            break;
        }
        let len = avail.len();
        let room = MAX_SINGLE_LINE_BYTES.saturating_sub(raw_buf.len());
        if room > 0 {
            raw_buf.extend_from_slice(&avail[..len.min(room)]);
        }
        reader.consume(len);
        total_read += len;
    }
    if total_read == 0 {
        return Ok(0);
    }
    crate::cp949::decode_utf8_or_cp949(raw_buf, out);
    Ok(total_read)
}

// =============================================================================
// TAR & ZIP Archive Streaming (Zero Unsafe, ZIP64 & Deflate Supported)
// =============================================================================

fn sanitize_archive_member_path(raw: &str) -> Option<String> {
    let norm = raw.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in norm.split('/') {
        let s = seg.trim();
        if s.is_empty() || s == "." {
            continue;
        }
        if s == ".." {
            return None;
        }
        parts.push(s);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn parse_tar_size(field: &[u8]) -> u64 {
    if !field.is_empty() && (field[0] & 0x80) != 0 {
        let mut val: u64 = u64::from(field[0] & 0x7f);
        for &b in &field[1..] {
            val = (val << 8) | u64::from(b);
        }
        return val;
    }
    let s = String::from_utf8_lossy(field);
    let trimmed = s.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    u64::from_str_radix(trimmed, 8).unwrap_or(0)
}

fn visit_tar_stream<R, F>(
    archive_id: &str,
    mut src: R,
    on_stream: &mut F,
) -> Result<(), String>
where
    R: Read,
    F: FnMut(&str, &str, &mut dyn BufRead) -> Result<(), String>,
{
    let mut hdr = [0u8; 512];
    let mut entries_seen = 0usize;

    loop {
        let n = read_exact_or_eof(&mut src, &mut hdr)?;
        if n == 0 || hdr.iter().all(|&b| b == 0) {
            break;
        }
        if n < 512 {
            break;
        }
        entries_seen += 1;
        if entries_seen > MAX_ARCHIVE_ENTRIES {
            return Err(format!(
                "tar archive `{archive_id}` exceeded entry limit ({MAX_ARCHIVE_ENTRIES})"
            ));
        }

        let typeflag = hdr[156];
        let size = parse_tar_size(&hdr[124..136]);
        let pad = (512 - (size % 512)) % 512;

        let name_raw = String::from_utf8_lossy(&hdr[0..100])
            .trim_end_matches('\0')
            .to_string();
        let prefix_raw = String::from_utf8_lossy(&hdr[345..500])
            .trim_end_matches('\0')
            .to_string();
        let full_name = if prefix_raw.is_empty() {
            name_raw
        } else {
            format!("{prefix_raw}/{name_raw}")
        };

        let is_regular = typeflag == 0 || typeflag == b'0';
        let safe_member = sanitize_archive_member_path(&full_name);
        if !is_regular || size == 0 || safe_member.as_deref().is_none_or(is_skipped_non_log_entry) {
            let mut skip = (&mut src).take(size.saturating_add(pad));
            std::io::copy(&mut skip, &mut std::io::sink())
                .map_err(|e| format!("tar skip error in `{archive_id}`: {e}"))?;
            continue;
        }

        let Some(member_clean) = safe_member else {
            continue;
        };
        let member_id = format!("{archive_id}::{member_clean}");
        let logical_low = member_clean.to_ascii_lowercase();
        let mut limited = (&mut src).take(size);

        if logical_low.ends_with(".gz") || logical_low.ends_with(".gzip") {
            let gz = MultiGzDecoder::new(&mut limited);
            let mut br = BufReader::with_capacity(128 * 1024, gz);
            let inner = logical_low
                .strip_suffix(".gz")
                .or_else(|| logical_low.strip_suffix(".gzip"))
                .unwrap_or(&logical_low);
            on_stream(&member_id, inner, &mut br)?;
        } else {
            let mut br = BufReader::with_capacity(128 * 1024, &mut limited);
            on_stream(&member_id, &logical_low, &mut br)?;
        }

        let remaining = limited.limit();
        if remaining > 0 {
            std::io::copy(&mut limited, &mut std::io::sink())
                .map_err(|e| format!("tar drain error in `{archive_id}`: {e}"))?;
        }
        if pad > 0 {
            let mut pad_r = (&mut src).take(pad);
            std::io::copy(&mut pad_r, &mut std::io::sink())
                .map_err(|e| format!("tar pad error in `{archive_id}`: {e}"))?;
        }
    }
    Ok(())
}

fn read_exact_or_eof<R: Read>(r: &mut R, buf: &mut [u8]) -> Result<usize, String> {
    let mut off = 0usize;
    while off < buf.len() {
        match r.read(&mut buf[off..]) {
            Ok(0) => break,
            Ok(n) => off += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("archive read error: {e}")),
        }
    }
    Ok(off)
}

fn visit_zip_archive<F>(
    path: &Path,
    archive_id: &str,
    mut dedup: Option<&mut DedupIndex>,
    summaries: &mut Vec<StreamSummary>,
    mut on_member: Option<&mut dyn FnMut(usize, usize, &str)>,
    on_stream: &mut F,
) -> Result<(), String>
where
    F: FnMut(&str, &str, &mut dyn BufRead) -> Result<(), String>,
{
    let mut file = open_forensic_readonly(path)?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("failed to stat `{}`: {e}", path.display()))?
        .len();
    if file_len < 22 {
        return Err(format!("invalid zip archive `{archive_id}`: too small"));
    }
    let tail_len = file_len.min(65_557) as usize;
    file.seek(SeekFrom::Start(file_len - tail_len as u64))
        .map_err(|e| format!("zip seek error: {e}"))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)
        .map_err(|e| format!("zip tail read error: {e}"))?;

    let eocd_pos = (0..=tail_len.saturating_sub(22))
        .rev()
        .find(|&i| tail[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| format!("invalid zip `{archive_id}`: EOCD signature not found"))?;

    let cd_size_32 = u64::from(read_le_u32(&tail, eocd_pos + 12));
    let cd_off_32 = u64::from(read_le_u32(&tail, eocd_pos + 16));
    let (cd_size, cd_off) = if cd_size_32 == 0xffff_ffff || cd_off_32 == 0xffff_ffff {
        resolve_zip64_eocd(&mut file, file_len, tail_len, eocd_pos)?
    } else {
        (cd_size_32, cd_off_32)
    };

    if cd_off.saturating_add(cd_size) > file_len || cd_size > 256 * 1024 * 1024 {
        return Err(format!("invalid zip central directory bounds in `{archive_id}`"));
    }
    file.seek(SeekFrom::Start(cd_off))
        .map_err(|e| format!("zip CD seek error: {e}"))?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd)
        .map_err(|e| format!("zip CD read error: {e}"))?;

    let mut total_eligible_members = 0usize;
    {
        let mut scan_pos = 0usize;
        let mut scan_count = 0usize;
        while scan_pos + 46 <= cd.len() {
            if cd[scan_pos..scan_pos + 4] != [0x50, 0x4b, 0x01, 0x02] {
                break;
            }
            scan_count += 1;
            if scan_count > MAX_ARCHIVE_ENTRIES {
                break;
            }
            let method = read_le_u16(&cd, scan_pos + 10);
            let mut comp_size = u64::from(read_le_u32(&cd, scan_pos + 20));
            let mut uncomp_size = u64::from(read_le_u32(&cd, scan_pos + 24));
            let name_len = read_le_u16(&cd, scan_pos + 28) as usize;
            let extra_len = read_le_u16(&cd, scan_pos + 30) as usize;
            let comment_len = read_le_u16(&cd, scan_pos + 32) as usize;
            let mut local_off = u64::from(read_le_u32(&cd, scan_pos + 42));
            let name_start = scan_pos + 46;
            let name_end = name_start.saturating_add(name_len).min(cd.len());
            let extra_start = name_end;
            let extra_end = extra_start.saturating_add(extra_len).min(cd.len());
            let name_str = String::from_utf8_lossy(&cd[name_start..name_end]);
            if comp_size == 0xffff_ffff || uncomp_size == 0xffff_ffff || local_off == 0xffff_ffff {
                parse_zip64_extra(
                    &cd[extra_start..extra_end],
                    &mut uncomp_size,
                    &mut comp_size,
                    &mut local_off,
                );
            }
            scan_pos = extra_end.saturating_add(comment_len);
            if !name_str.ends_with('/')
                && comp_size > 0
                && (method == 0 || method == 8)
                && sanitize_archive_member_path(&name_str)
                    .is_some_and(|c| !is_skipped_non_log_entry(&c))
            {
                total_eligible_members += 1;
            }
        }
    }

    let mut pos = 0usize;
    let mut count = 0usize;
    let mut member_idx = 0usize;
    while pos + 46 <= cd.len() {
        if cd[pos..pos + 4] != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        count += 1;
        if count > MAX_ARCHIVE_ENTRIES {
            return Err(format!(
                "zip archive `{archive_id}` exceeded entry limit ({MAX_ARCHIVE_ENTRIES})"
            ));
        }
        let method = read_le_u16(&cd, pos + 10);
        let crc32 = read_le_u32(&cd, pos + 16);
        let mut comp_size = u64::from(read_le_u32(&cd, pos + 20));
        let mut uncomp_size = u64::from(read_le_u32(&cd, pos + 24));
        let name_len = read_le_u16(&cd, pos + 28) as usize;
        let extra_len = read_le_u16(&cd, pos + 30) as usize;
        let comment_len = read_le_u16(&cd, pos + 32) as usize;
        let mut local_off = u64::from(read_le_u32(&cd, pos + 42));

        let name_start = pos + 46;
        let name_end = name_start.saturating_add(name_len).min(cd.len());
        let extra_start = name_end;
        let extra_end = extra_start.saturating_add(extra_len).min(cd.len());
        let name_str = String::from_utf8_lossy(&cd[name_start..name_end]).to_string();

        if comp_size == 0xffff_ffff || uncomp_size == 0xffff_ffff || local_off == 0xffff_ffff {
            parse_zip64_extra(
                &cd[extra_start..extra_end],
                &mut uncomp_size,
                &mut comp_size,
                &mut local_off,
            );
        }
        pos = extra_end.saturating_add(comment_len);

        if name_str.ends_with('/') || comp_size == 0 {
            continue;
        }
        let Some(clean_name) = sanitize_archive_member_path(&name_str) else {
            continue;
        };
        if is_skipped_non_log_entry(&clean_name) {
            continue;
        }
        if method != 0 && method != 8 {
            continue;
        }

        let member_id = format!("{archive_id}::{clean_name}");
        if let Some(ref mut d) = dedup {
            if d.check_and_register_zip_member(crc32, uncomp_size) {
                summaries.push(StreamSummary {
                    entry_id: member_id,
                    format: String::from("deduplicated_zip_member"),
                    detected_version: String::from("Skipped duplicate archive member (matched sibling CRC32+size)"),
                    deduplicated: true,
                    ..StreamSummary::default()
                });
                continue;
            }
        }

        // Read local header to find exact compressed data start
        file.seek(SeekFrom::Start(local_off))
            .map_err(|e| format!("zip local seek error: {e}"))?;
        let mut lhdr = [0u8; 30];
        file.read_exact(&mut lhdr)
            .map_err(|e| format!("zip local header read error: {e}"))?;
        if lhdr[0..4] != [0x50, 0x4b, 0x03, 0x04] {
            continue;
        }
        let lname_len = u64::from(read_le_u16(&lhdr, 26));
        let lextra_len = u64::from(read_le_u16(&lhdr, 28));
        let data_start = local_off
            .saturating_add(30)
            .saturating_add(lname_len)
            .saturating_add(lextra_len);
        if data_start.saturating_add(comp_size) > file_len {
            continue;
        }
        file.seek(SeekFrom::Start(data_start))
            .map_err(|e| format!("zip data seek error: {e}"))?;

        let logical_low = clean_name.to_ascii_lowercase();
        member_idx += 1;
        if let Some(cb) = on_member.as_deref_mut() {
            cb(member_idx, total_eligible_members, &clean_name);
        }
        let limited = (&mut file).take(comp_size);
        if method == 0 {
            let mut br = BufReader::with_capacity(256 * 1024, limited);
            on_stream(&member_id, &logical_low, &mut br)?;
        } else {
            let def = DeflateDecoder::new(limited);
            let mut br = BufReader::with_capacity(256 * 1024, def);
            on_stream(&member_id, &logical_low, &mut br)?;
        }
    }
    Ok(())
}

fn resolve_zip64_eocd(
    file: &mut File,
    file_len: u64,
    tail_len: usize,
    eocd_pos: usize,
) -> Result<(u64, u64), String> {
    let eocd_abs = file_len - tail_len as u64 + eocd_pos as u64;
    if eocd_abs < 20 {
        return Err(String::from("invalid zip64 locator position"));
    }
    file.seek(SeekFrom::Start(eocd_abs - 20))
        .map_err(|e| format!("zip64 locator seek error: {e}"))?;
    let mut loc = [0u8; 20];
    file.read_exact(&mut loc)
        .map_err(|e| format!("zip64 locator read error: {e}"))?;
    if loc[0..4] != [0x50, 0x4b, 0x06, 0x07] {
        return Err(String::from("missing zip64 EOCD locator"));
    }
    let z64_off = read_le_u64(&loc, 8);
    file.seek(SeekFrom::Start(z64_off))
        .map_err(|e| format!("zip64 EOCD seek error: {e}"))?;
    let mut rec = [0u8; 56];
    file.read_exact(&mut rec)
        .map_err(|e| format!("zip64 EOCD read error: {e}"))?;
    if rec[0..4] != [0x50, 0x4b, 0x06, 0x06] {
        return Err(String::from("invalid zip64 EOCD record"));
    }
    Ok((read_le_u64(&rec, 40), read_le_u64(&rec, 48)))
}

fn parse_zip64_extra(extra: &[u8], uncomp_size: &mut u64, comp_size: &mut u64, local_off: &mut u64) {
    let mut i = 0usize;
    while i + 4 <= extra.len() {
        let tag = read_le_u16(extra, i);
        let sz = read_le_u16(extra, i + 2) as usize;
        let data_start = i + 4;
        let data_end = data_start.saturating_add(sz).min(extra.len());
        if tag == 0x0001 {
            let mut cur = data_start;
            if *uncomp_size == 0xffff_ffff && cur + 8 <= data_end {
                *uncomp_size = read_le_u64(extra, cur);
                cur += 8;
            }
            if *comp_size == 0xffff_ffff && cur + 8 <= data_end {
                *comp_size = read_le_u64(extra, cur);
                cur += 8;
            }
            if *local_off == 0xffff_ffff && cur + 8 <= data_end {
                *local_off = read_le_u64(extra, cur);
            }
            return;
        }
        i = data_end;
    }
}

fn read_le_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_le_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_le_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}
