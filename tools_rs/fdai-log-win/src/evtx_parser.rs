//! 100% Pure-Rust `#![forbid(unsafe_code)]` streaming binary Windows Event Log (`.evtx`) parser.
//!
//! Implements the MS-EVEN6 / EVTX chunk (`ElfFile\0` / `ElfChnk\0`) and BinXML decoder directly
//! over sequential 64 KiB chunk reads so multi-gigabyte `.evtx` files (including active/dirty
//! files copied from live compromised Windows servers) stream with constant memory.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::io::Read;

use crate::model::{LogDomain, OnPremEvent};
use crate::time_util::{filetime_to_unix_ms, unix_ms_to_iso_utc};

pub const EVTX_FILE_HEADER_SIZE: usize = 4096;
pub const EVTX_CHUNK_SIZE: usize = 65_536;
pub const EVTX_CHUNK_HEADER_SIZE: usize = 512;
const EVTX_FILE_MAGIC: &[u8; 8] = b"ElfFile\0";
const EVTX_CHUNK_MAGIC: &[u8; 8] = b"ElfChnk\0";
const EVTX_RECORD_MAGIC: u32 = 0x0000_2a2a;
const MAX_BINXML_DEPTH: usize = 32;
const MAX_CHUNK_RECORDS: usize = 8_192;

/// Summary returned after streaming an `.evtx` file/member.
#[derive(Clone, Debug, Default)]
pub struct EvtxStreamStats {
    pub chunks_read: u64,
    pub records_parsed: u64,
    pub parse_warnings: u64,
    pub integrity: EvtxIntegrity,
}

/// Structural integrity facts observed while streaming one `.evtx` file.
///
/// A checksum stored as zero is reported as `*_absent` (unverifiable). A dirty flag is not proof
/// that checksum mismatches are benign; they are retained separately as unverifiable evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvtxIntegrity {
    pub chunks_total: u64,
    pub declared_chunks: u64,
    pub file_header_crc_failure: bool,
    pub file_header_crc_absent: bool,
    pub header_crc_failures: u64,
    pub header_crc_absent: u64,
    pub data_crc_failures: u64,
    pub data_crc_absent: u64,
    pub crc_stale_in_dirty_file: u64,
    pub unparsable_chunks: u64,
    pub truncated_chunks: u64,
    /// Records the chunk headers claim exist (`last_record_id - first_record_id + 1`).
    pub records_expected: u64,
    /// Record frames whose magic and size were valid.
    pub records_framed: u64,
    /// Framed records whose BinXML payload did not decode into an event.
    pub records_undecoded: u64,
    pub file_dirty: bool,
}

impl EvtxIntegrity {
    /// Records the chunk headers claim exist but that were not even framed (cut off or erased).
    #[must_use]
    pub fn records_unframed(&self) -> u64 {
        self.records_expected.saturating_sub(self.records_framed)
    }

    /// Total records that could not be turned into events for any structural reason.
    #[must_use]
    pub fn records_lost(&self) -> u64 {
        self.records_unframed().saturating_add(self.records_undecoded)
    }

    /// `true` when a structural defect or unverifiable offline checksum was observed.
    #[must_use]
    pub fn has_hard_defect(&self) -> bool {
        self.file_header_crc_failure
            || (self.file_header_crc_absent && !self.file_dirty)
            || self.header_crc_failures > 0
            || self.data_crc_failures > 0
            || self.crc_stale_in_dirty_file > 0
            || (!self.file_dirty && self.header_crc_absent.saturating_add(self.data_crc_absent) > 0)
            || self.unparsable_chunks > 0
            || self.truncated_chunks > 0
            || self.records_lost() > 0
            || (self.declared_chunks > 0 && self.chunks_total < self.declared_chunks)
    }
}

fn crc32_ieee(parts: &[&[u8]]) -> u32 {
    let mut crc = flate2::Crc::new();
    for p in parts {
        crc.update(p);
    }
    crc.sum()
}

/// Check if an 8-byte buffer starts with the Windows `.evtx` magic header (`ElfFile\0`).
#[must_use]
pub fn is_evtx_magic(prefix: &[u8]) -> bool {
    prefix.len() >= 8 && &prefix[..8] == EVTX_FILE_MAGIC
}

/// Stream records from an `.evtx` reader in 64 KiB chunks, invoking `on_event` per parsed record.
pub fn stream_evtx_reader<R, F>(
    reader: &mut R,
    source_file: &str,
    mut on_event: F,
) -> Result<EvtxStreamStats, String>
where
    R: Read + ?Sized,
    F: FnMut(OnPremEvent),
{
    let mut header = [0u8; EVTX_FILE_HEADER_SIZE];
    let n = read_full_or_eof(reader, &mut header)?;
    if n < 128 || !is_evtx_magic(&header) {
        return Err(format!("invalid EVTX file header in `{source_file}`"));
    }

    let mut stats = EvtxStreamStats::default();
    stats.integrity.file_dirty = read_le_u32(&header, 120).is_some_and(|flags| flags & 0x1 != 0);
    stats.integrity.declared_chunks = read_le_u16(&header, 42).map_or(0, u64::from);
    match read_le_u32(&header, 124) {
        Some(0) | None => stats.integrity.file_header_crc_absent = true,
        Some(stored) => {
            stats.integrity.file_header_crc_failure = crc32_ieee(&[&header[..120]]) != stored;
        }
    }
    let mut chunk_buf = vec![0u8; EVTX_CHUNK_SIZE];

    loop {
        let read_n = read_full_or_eof(reader, &mut chunk_buf)?;
        if read_n == 0 {
            break;
        }
        if read_n < EVTX_CHUNK_HEADER_SIZE || &chunk_buf[..8] != EVTX_CHUNK_MAGIC {
            // Trailing zero-filled pre-allocated chunks are normal in active EVTX files.
            if chunk_buf[..read_n.min(64)].iter().all(|&b| b == 0) {
                continue;
            }
            stats.parse_warnings = stats.parse_warnings.saturating_add(1);
            stats.integrity.unparsable_chunks = stats.integrity.unparsable_chunks.saturating_add(1);
            continue;
        }
        stats.chunks_read = stats.chunks_read.saturating_add(1);
        stats.integrity.chunks_total = stats.integrity.chunks_total.saturating_add(1);
        if read_n < EVTX_CHUNK_SIZE {
            stats.integrity.truncated_chunks = stats.integrity.truncated_chunks.saturating_add(1);
        }
        parse_evtx_chunk(
            &chunk_buf[..read_n],
            source_file,
            &mut stats,
            &mut on_event,
        );
    }

    Ok(stats)
}

/// Verify the chunk header and event-record checksums (MS-EVEN6 chunk layout).
fn verify_chunk_checksums(chunk: &[u8], limit: usize, integrity: &mut EvtxIntegrity) {
    if chunk.len() < EVTX_CHUNK_SIZE {
        return;
    }
    let stored_header = read_le_u32(chunk, 124).unwrap_or(0);
    let stored_data = read_le_u32(chunk, 52).unwrap_or(0);
    let mut stale = false;
    if stored_header == 0 {
        integrity.header_crc_absent = integrity.header_crc_absent.saturating_add(1);
    } else if crc32_ieee(&[&chunk[..120], &chunk[128..EVTX_CHUNK_HEADER_SIZE]]) != stored_header {
        stale = true;
        if !integrity.file_dirty {
            integrity.header_crc_failures = integrity.header_crc_failures.saturating_add(1);
        }
    }
    if stored_data == 0 {
        integrity.data_crc_absent = integrity.data_crc_absent.saturating_add(1);
    } else if limit > EVTX_CHUNK_HEADER_SIZE
        && limit <= chunk.len()
        && crc32_ieee(&[&chunk[EVTX_CHUNK_HEADER_SIZE..limit]]) != stored_data
    {
        stale = true;
        if !integrity.file_dirty {
            integrity.data_crc_failures = integrity.data_crc_failures.saturating_add(1);
        }
    }
    if stale && integrity.file_dirty {
        integrity.crc_stale_in_dirty_file = integrity.crc_stale_in_dirty_file.saturating_add(1);
    }
}

fn read_full_or_eof<R: Read + ?Sized>(reader: &mut R, buf: &mut [u8]) -> Result<usize, String> {
    let mut total = 0usize;
    while total < buf.len() {
        match reader.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("EVTX stream read error: {e}")),
        }
    }
    Ok(total)
}

/// Find the next structurally valid record frame at or after `from` (magic, plausible size, and
/// a trailing copy of the size), or `None` when the remainder of the chunk holds no record.
fn resync_record_frame(chunk: &[u8], from: usize, limit: usize) -> Option<usize> {
    let end = limit.min(chunk.len());
    let mut p = from;
    while p + 28 <= end {
        if read_le_u32(chunk, p) == Some(EVTX_RECORD_MAGIC) {
            if let Some(size) = read_le_u32(chunk, p + 4).map(|v| v as usize) {
                if size >= 28
                    && p + size <= chunk.len()
                    && read_le_u32(chunk, p + size - 4).map(|v| v as usize) == Some(size)
                {
                    return Some(p);
                }
            }
        }
        p += 1;
    }
    None
}

fn parse_evtx_chunk<F>(
    chunk: &[u8],
    source_file: &str,
    stats: &mut EvtxStreamStats,
    on_event: &mut F,
) where
    F: FnMut(OnPremEvent),
{
    let free_space_off = read_le_u32(chunk, 48).unwrap_or(chunk.len() as u32) as usize;
    // Active/unsealed chunks sometimes report a stale free_space_offset; cap safely to chunk length.
    let limit = if free_space_off >= EVTX_CHUNK_HEADER_SIZE && free_space_off <= chunk.len() {
        free_space_off
    } else {
        chunk.len()
    };

    let mut pos = EVTX_CHUNK_HEADER_SIZE;
    let mut seen_in_chunk = 0usize;
    verify_chunk_checksums(chunk, limit, &mut stats.integrity);
    let first_id = read_le_u64(chunk, 24).unwrap_or(0);
    let last_id = read_le_u64(chunk, 32).unwrap_or(0);
    if first_id > 0 && last_id >= first_id && last_id - first_id < (MAX_CHUNK_RECORDS as u64) {
        stats.integrity.records_expected = stats
            .integrity
            .records_expected
            .saturating_add(last_id - first_id + 1);
    }
    while pos + 28 <= limit && seen_in_chunk < MAX_CHUNK_RECORDS {
        let framed = read_le_u32(chunk, pos)
            .filter(|m| *m == EVTX_RECORD_MAGIC)
            .and_then(|_| read_le_u32(chunk, pos + 4))
            .map(|v| v as usize)
            .filter(|size| *size >= 28 && pos + *size <= chunk.len());
        let size = match framed {
            Some(size) => size,
            None => {
                if chunk[pos..limit.min(pos + 64)].iter().all(|&b| b == 0) {
                    break;
                }
                stats.parse_warnings = stats.parse_warnings.saturating_add(1);
                // Corruption or tampering mid-chunk: resynchronize on the next record whose
                // leading and trailing size fields agree so later records are not silently lost.
                let Some(next) = resync_record_frame(chunk, pos + 1, limit) else {
                    break;
                };
                pos = next;
                continue;
            }
        };
        stats.integrity.records_framed = stats.integrity.records_framed.saturating_add(1);
        let record_id = read_le_u64(chunk, pos + 8).unwrap_or(0);
        let written_ft = read_le_u64(chunk, pos + 16).unwrap_or(0);
        let binxml_start = pos + 24;
        let binxml_end = pos + size - 4;

        let mut collector = EvtxEventCollector::new(record_id, written_ft, source_file);
        let mut cursor = binxml_start;
        let parse_failed =
            parse_binxml_stream(chunk, &mut cursor, binxml_end, &[], 0, &mut collector).is_err();
        let event = collector.into_event();
        if parse_failed || event.is_none() {
            stats.parse_warnings = stats.parse_warnings.saturating_add(1);
        }

        if let Some(ev) = event {
            stats.records_parsed = stats.records_parsed.saturating_add(1);
            on_event(ev);
        } else {
            stats.integrity.records_undecoded = stats.integrity.records_undecoded.saturating_add(1);
        }

        pos += size;
        seen_in_chunk += 1;
    }
}

#[derive(Clone, Copy, Debug)]
struct SubValue {
    val_type: u8,
    chunk_start: usize,
    chunk_len: usize,
}

struct EvtxEventCollector<'a> {
    record_id: u64,
    written_ft: u64,
    source_file: &'a str,
    event_id: Option<u32>,
    time_created_ms: Option<i64>,
    channel: String,
    provider: String,
    computer: String,
    fields: BTreeMap<String, String>,
    positional_data_idx: usize,
    raw_fragments: Vec<String>,
}

impl<'a> EvtxEventCollector<'a> {
    fn new(record_id: u64, written_ft: u64, source_file: &'a str) -> Self {
        Self {
            record_id,
            written_ft,
            source_file,
            event_id: None,
            time_created_ms: None,
            channel: String::new(),
            provider: String::new(),
            computer: String::new(),
            fields: BTreeMap::new(),
            positional_data_idx: 0,
            raw_fragments: Vec::new(),
        }
    }

    fn record_element(&mut self, tag: &str, attrs: &[(String, String)], text: &str) {
        let t = text.trim();
        let low = tag.to_ascii_lowercase();
        match low.as_str() {
            "eventid" => {
                if let Ok(id) = t.parse::<u32>() {
                    self.event_id = Some(id);
                }
            }
            "channel" if !t.is_empty() => {
                self.channel = t.to_string();
            }
            "computer" if !t.is_empty() => {
                self.computer = t.to_string();
            }
            "provider" => {
                for (k, v) in attrs {
                    if k.eq_ignore_ascii_case("name") && !v.is_empty() {
                        self.provider = v.clone();
                    }
                }
            }
            "timecreated" => {
                for (k, v) in attrs {
                    if k.eq_ignore_ascii_case("systemtime") {
                        if let Some(ms) = crate::time_util::parse_flexible_timestamp_ms(v) {
                            self.time_created_ms = Some(ms);
                        }
                    }
                }
            }
            "data" => {
                let name = attrs
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("name"))
                    .map(|(_, v)| v.clone())
                    .unwrap_or_else(|| {
                        self.positional_data_idx += 1;
                        format!("Data{}", self.positional_data_idx)
                    });
                if !t.is_empty() && t != "-" {
                    self.fields.insert(name.clone(), t.to_string());
                    if self.raw_fragments.len() < 48 {
                        self.raw_fragments.push(format!("{name}={t}"));
                    }
                }
            }
            "eventrecordid" => {
                if self.record_id == 0 {
                    if let Ok(id) = t.parse::<u64>() {
                        self.record_id = id;
                    }
                }
            }
            _ => {
                // Capture UserData / custom schema leaf elements (e.g. Param1, TargetUserName, ScriptBlockText).
                if !t.is_empty()
                    && t != "-"
                    && !matches!(
                        low.as_str(),
                        "event" | "system" | "eventdata" | "userdata" | "execution" | "security" | "correlation"
                    )
                {
                    self.fields.entry(tag.to_string()).or_insert_with(|| t.to_string());
                    if self.raw_fragments.len() < 48 {
                        self.raw_fragments.push(format!("{tag}={t}"));
                    }
                }
                if low == "security" {
                    for (k, v) in attrs {
                        if k.eq_ignore_ascii_case("userid") && !v.is_empty() {
                            self.fields.entry(String::from("SecurityUserID")).or_insert_with(|| v.clone());
                        }
                    }
                }
            }
        }
    }

    fn into_event(self) -> Option<OnPremEvent> {
        if self.event_id.is_none() && self.channel.is_empty() && self.fields.is_empty() {
            return None;
        }
        let ts_ms = self
            .time_created_ms
            .or_else(|| filetime_to_unix_ms(self.written_ft))
            .unwrap_or(0);

        let mut ev = OnPremEvent {
            timestamp_ms: ts_ms,
            domain: None,
            channel: self.channel,
            provider: self.provider,
            computer: self.computer,
            event_id: self.event_id,
            record_id: Some(self.record_id),
            fields: self.fields,
            raw_excerpt: truncate_excerpt(&self.raw_fragments.join(" | "), 1200),
            source_file: self.source_file.to_string(),
            source_pointer: format!("EventRecordID:{}", self.record_id),
            ..OnPremEvent::default()
        };
        normalize_windows_event_fields(&mut ev);
        Some(ev)
    }
}

fn field_ci_map<'a>(fields: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    if let Some(v) = fields.get(key) {
        return Some(v.as_str());
    }
    fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

/// User name and client address from the positional `<string>` payload of SQL Server event 18456.
fn sql_login_failure(payload: &str) -> (String, String) {
    let user = payload
        .split("<string>")
        .nth(1)
        .and_then(|s| s.split("</string>").next())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let client = payload
        .split("[CLIENT:")
        .nth(1)
        .and_then(|s| s.split(']').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.eq_ignore_ascii_case("<local machine>"))
        .unwrap_or_default();
    (user, client)
}

/// Populate canonical actor, target_user, source_ip, source_host, auth_package, sub_status,
/// process, command_line, logon_type, and domain from Windows EventData / UserData key-value fields
/// across Windows Server 2008 R2 through 2025, Sysmon, RDP, NTLM, WinRM, and WMI schemas.
pub fn normalize_windows_event_fields(ev: &mut OnPremEvent) {
    let pick = |fields: &BTreeMap<String, String>, keys: &[&str]| -> String {
        for &k in keys {
            if let Some(v) = field_ci_map(fields, k) {
                let s = v.trim();
                if !s.is_empty() && s != "-" && s != "0x0" {
                    return s.to_string();
                }
            }
        }
        String::new()
    };

    // Event-specific positional UserData / Data mapping (e.g., RDP 1149 Param1=User, Param2=Domain, Param3=IP)
    if ev.event_id == Some(1149) {
        let p1 = pick(&ev.fields, &["Param1"]);
        let p2 = pick(&ev.fields, &["Param2"]);
        let p3 = pick(&ev.fields, &["Param3"]);
        if ev.actor.is_empty() && !p1.is_empty() {
            ev.actor = combine_domain_user(&p2, &p1);
        }
        if ev.target_user.is_empty() && !p1.is_empty() {
            ev.target_user = combine_domain_user(&p2, &p1);
        }
        if ev.source_ip.is_empty() && !p3.is_empty() {
            ev.source_ip = clean_ip(&p3);
        }
    }

    if ev.event_id == Some(18456) {
        let payload = pick(&ev.fields, &["Data1", "Data"]);
        let (user, client) = sql_login_failure(&payload);
        if ev.actor.is_empty() && !user.is_empty() {
            ev.actor = user.clone();
        }
        if ev.target_user.is_empty() && !user.is_empty() {
            ev.target_user = user;
        }
        if ev.source_ip.is_empty() && !client.is_empty() {
            ev.source_ip = clean_ip(&client);
        }
    }

    if ev.actor.is_empty() {
        let dom = pick(
            &ev.fields,
            &["SubjectDomainName", "TargetDomainName", "DomainName", "Domain"],
        );
        let user = pick(
            &ev.fields,
            &[
                "SubjectUserName",
                "User",
                "AccountName",
                "UserName",
                "ClientUserName",
                "Account",
                "SecurityUserID",
            ],
        );
        ev.actor = combine_domain_user(&dom, &user);
    }
    if ev.target_user.is_empty() {
        let dom = pick(&ev.fields, &["TargetDomainName", "MemberSid", "Domain"]);
        let user = pick(
            &ev.fields,
            &[
                "TargetUserName",
                "MemberName",
                "TargetAccountName",
                "SamAccountName",
                "UserName",
                "AccountName",
            ],
        );
        ev.target_user = combine_domain_user(&dom, &user);
    }
    if ev.source_host.is_empty() {
        ev.source_host = pick(
            &ev.fields,
            &[
                "WorkstationName",
                "Workstation",
                "CallerComputerName",
                "ClientName",
                "SourceWorkstation",
                "WorkstationName",
            ],
        );
    }
    if ev.source_ip.is_empty() {
        let raw_ip = pick(
            &ev.fields,
            &[
                "IpAddress",
                "SourceAddress",
                "ClientAddress",
                "SourceIp",
                "SourceNetworkAddress",
                "Address",
                "DestAddress",
            ],
        );
        ev.source_ip = clean_ip(&raw_ip);
        if ev.source_ip.is_empty() && !ev.source_host.is_empty() {
            // Event 4776 carries Workstation rather than IpAddress; keep source_host populated.
        }
    }
    if ev.logon_type.is_none() {
        ev.logon_type = field_ci_map(&ev.fields, "LogonType")
            .and_then(|v| v.trim().parse::<u32>().ok());
    }
    if ev.auth_package.is_empty() {
        ev.auth_package = pick(
            &ev.fields,
            &[
                "AuthenticationPackageName",
                "LmPackageName",
                "LogonProcessName",
                "PackageName",
            ],
        );
    }
    if ev.sub_status.is_empty() {
        ev.sub_status = pick(
            &ev.fields,
            &["SubStatus", "FailureCode", "ErrorCode", "Status"],
        );
    }
    if ev.status_code.is_empty() {
        ev.status_code = pick(
            &ev.fields,
            &[
                "Status",
                "SubStatus",
                "FailureCode",
                "FailureReason",
                "TicketEncryptionType",
                "PreAuthType",
                "ErrorCode",
            ],
        );
    }
    if ev.process_name.is_empty() {
        ev.process_name = pick(
            &ev.fields,
            &[
                "NewProcessName",
                "Image",
                "ProcessName",
                "SourceImage",
                "Application",
                "ServiceFileName",
                "ImagePath",
                "ClientProcessName",
            ],
        );
    }
    if ev.parent_process.is_empty() {
        ev.parent_process = pick(
            &ev.fields,
            &["ParentProcessName", "ParentImage", "CallerProcessName", "CreatorProcessName"],
        );
    }
    if ev.command_line.is_empty() {
        ev.command_line = pick(
            &ev.fields,
            &[
                "CommandLine",
                "ScriptBlockText",
                "ImagePath",
                "ServiceFileName",
                "TaskContent",
                "Payload",
                "HostApplication",
                "Consumer",
                "Query",
            ],
        );
    }
    if ev.target_object.is_empty() {
        ev.target_object = pick(
            &ev.fields,
            &[
                "TargetObject",
                "TargetFilename",
                "TargetImage",
                "ServiceName",
                "TaskName",
                "ObjectName",
                "ObjectDN",
                "ShareName",
                "RelativeTargetName",
                "TargetServerName",
                "AttributeLDAPDisplayName",
                "RuleName",
                "Operation",
            ],
        );
    }
    if ev.domain.is_none() {
        ev.domain = Some(classify_windows_event_domain(ev));
    }
}

#[must_use]
pub fn classify_windows_event_domain(ev: &OnPremEvent) -> LogDomain {
    let ch = ev.channel.to_ascii_lowercase();
    let prov = ev.provider.to_ascii_lowercase();
    if ch.contains("exchange") || prov.contains("exchange") {
        return LogDomain::ExchangeServer;
    }
    if ch.contains("directory service")
        || ch.contains("ad fs")
        || ch.contains("adfs")
        || ch.contains("dns server")
        || ch.contains("ntlm")
        || prov.contains("active directory")
        || prov.contains("certificationauthority")
        || prov.contains("ntlm")
    {
        return LogDomain::ActiveDirectory;
    }
    if let Some(id) = ev.event_id {
        if id == 4662 {
            // Event 4662 fires on workstations for local WMI/BitLocker (`ObjectServer=WMI`);
            // only Active Directory Directory Service (`ObjectServer=DS`) belongs to AD.
            let obj_srv = field_ci_map(&ev.fields, "ObjectServer")
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if obj_srv.is_empty() || obj_srv == "ds" || obj_srv.contains("directory") {
                return LogDomain::ActiveDirectory;
            }
            return LogDomain::WindowsEvent;
        }
        if matches!(
            id,
            4692 | 4693 | 4694 | 4695 | 4768 | 4769 | 4771 | 4776 | 4720 | 4722 | 4723
                | 4724 | 4728 | 4732 | 4738 | 4740 | 4742 | 4756 | 4765 | 4766 | 4886 | 4887
                | 4898 | 4899 | 5136 | 5137 | 5141 | 8004 | 8005 | 1644 | 2889 | 1200 | 1202
        ) {
            return LogDomain::ActiveDirectory;
        }
    }
    LogDomain::WindowsEvent
}

fn combine_domain_user(domain: &str, user: &str) -> String {
    let u = user.trim();
    if u.is_empty() || u == "-" {
        return String::new();
    }
    let d = domain.trim();
    if d.is_empty() || d == "-" || u.contains('\\') || u.contains('@') || d.starts_with("S-1-") {
        u.to_string()
    } else {
        format!("{d}\\{u}")
    }
}

/// Normalize IPv4, IPv4:port, IPv4-mapped IPv6 (`::ffff:1.2.3.4`), and bracketed IPv6 (`[::ffff:1.2.3.4]:54321`).
#[must_use]
pub fn clean_ip(raw: &str) -> String {
    let mut s = raw.trim().trim_matches('"');
    if s.is_empty() || s == "-" || s == "::" {
        return String::new();
    }
    // Handle bracketed IPv6 with optional port: `[::ffff:10.0.0.1]:54321` or `[2001:db8::1]:443`
    if let Some(rest) = s.strip_prefix('[') {
        if let Some((inside, _after)) = rest.split_once(']') {
            s = inside;
        } else {
            s = rest;
        }
    } else if s.matches(':').count() == 1 {
        // Plain IPv4:port (e.g. `198.51.100.77:51234`)
        if let Some((host, port)) = s.split_once(':') {
            if port.chars().all(|c| c.is_ascii_digit()) {
                s = host;
            }
        }
    }
    if let Some(stripped) = s
        .strip_prefix("::ffff:")
        .or_else(|| s.strip_prefix("::FFFF:"))
    {
        return stripped.to_string();
    }
    s.to_string()
}

fn truncate_excerpt(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}

// =============================================================================
// BinXML Stream & Template Decoder
// =============================================================================

fn parse_binxml_stream(
    chunk: &[u8],
    cursor: &mut usize,
    end: usize,
    subs: &[SubValue],
    depth: usize,
    out: &mut EvtxEventCollector<'_>,
) -> Result<(), String> {
    if depth > MAX_BINXML_DEPTH {
        return Err(String::from("BinXML nesting depth limit exceeded"));
    }
    while *cursor < end {
        let tok = chunk[*cursor];
        *cursor += 1;
        match tok {
            0x00 => break, // EOF
            0x0f => {
                // Fragment header: major(1), minor(1), flags(1)
                if *cursor + 3 > end {
                    break;
                }
                *cursor += 3;
            }
            0x01 | 0x41 => {
                parse_element(chunk, cursor, end, tok, subs, depth, out)?;
            }
            0x0c => {
                parse_template_instance(chunk, cursor, end, depth, out)?;
            }
            0x04 => {
                // Unexpected end tag at stream root - stop safely.
                break;
            }
            _ => {
                // Unknown top-level token - advance defensively without infinite loop.
                break;
            }
        }
    }
    Ok(())
}

fn parse_element(
    chunk: &[u8],
    cursor: &mut usize,
    end: usize,
    tok: u8,
    subs: &[SubValue],
    depth: usize,
    out: &mut EvtxEventCollector<'_>,
) -> Result<(), String> {
    if depth > MAX_BINXML_DEPTH {
        return Err(String::from("BinXML element depth limit exceeded"));
    }
    if *cursor + 10 > end {
        return Err(String::from("truncated BinXML element header"));
    }
    // dependency_id: u16, data_size: u32, name_offset: u32
    let _dep_id = read_le_u16(chunk, *cursor).unwrap_or(0);
    let _data_size = read_le_u32(chunk, *cursor + 2).unwrap_or(0);
    let name_offset = read_le_u32(chunk, *cursor + 6).unwrap_or(0) as usize;
    *cursor += 10;

    let tag_name = read_chunk_name(chunk, name_offset, cursor);

    let mut attrs: Vec<(String, String)> = Vec::new();
    if (tok & 0x40) != 0 {
        // Attribute list: size(u32) + attribute tokens
        if *cursor + 4 > end {
            return Err(String::from("truncated BinXML attribute list size"));
        }
        let attr_list_size = read_le_u32(chunk, *cursor).unwrap_or(0) as usize;
        *cursor += 4;
        let attr_end = (*cursor).saturating_add(attr_list_size).min(end);
        while *cursor < attr_end {
            let atok = chunk[*cursor];
            *cursor += 1;
            if atok != 0x06 && atok != 0x46 {
                break;
            }
            if *cursor + 4 > attr_end {
                break;
            }
            let aname_off = read_le_u32(chunk, *cursor).unwrap_or(0) as usize;
            *cursor += 4;
            let attr_name = read_chunk_name(chunk, aname_off, cursor);
            let mut attr_val = String::new();
            // Attribute value is a ValueText / Substitution sequence terminated by next attr or end.
            while *cursor < attr_end {
                let vtok = chunk[*cursor];
                if vtok == 0x06 || vtok == 0x46 {
                    break;
                }
                *cursor += 1;
                match vtok {
                    0x05 | 0x45 => {
                        if let Some(s) = read_inline_value(chunk, cursor, attr_end) {
                            attr_val.push_str(&s);
                        }
                    }
                    0x0d | 0x0e => {
                        if let Some(s) = read_substitution(chunk, cursor, attr_end, subs, depth + 1, out) {
                            attr_val.push_str(&s);
                        }
                    }
                    0x07 | 0x47 => {
                        // CharRef (u16)
                        if *cursor + 2 <= attr_end {
                            if let Some(ch) = read_le_u16(chunk, *cursor).and_then(|c| char::from_u32(u32::from(c))) {
                                attr_val.push(ch);
                            }
                            *cursor += 2;
                        }
                    }
                    0x08 | 0x48 => {
                        if *cursor + 4 <= attr_end {
                            let eoff = read_le_u32(chunk, *cursor).unwrap_or(0) as usize;
                            *cursor += 4;
                            let ent = read_chunk_name(chunk, eoff, cursor);
                            attr_val.push_str(decode_xml_entity(&ent));
                        }
                    }
                    0x09 | 0x49 => {
                        if *cursor + 4 <= attr_end {
                            let eoff = read_le_u32(chunk, *cursor).unwrap_or(0) as usize;
                            *cursor += 4;
                            let _ = read_chunk_name(chunk, eoff, cursor);
                        }
                    }
                    _ => break,
                }
                if (vtok & 0x40) == 0 {
                    break;
                }
            }
            attrs.push((attr_name, attr_val));
            if (atok & 0x40) == 0 {
                break;
            }
        }
        if *cursor < attr_end {
            *cursor = attr_end;
        }
    }

    if *cursor >= end {
        out.record_element(&tag_name, &attrs, "");
        return Ok(());
    }

    let close_tok = chunk[*cursor];
    *cursor += 1;
    if close_tok == 0x03 {
        // CloseEmptyElementTag (`/>`)
        out.record_element(&tag_name, &attrs, "");
        return Ok(());
    }
    if close_tok != 0x02 {
        // Malformed close start tag - record attributes we have and bail cleanly.
        out.record_element(&tag_name, &attrs, "");
        return Ok(());
    }

    // Element content until EndElementTag (0x04)
    let mut text = String::new();
    while *cursor < end {
        let ctok = chunk[*cursor];
        *cursor += 1;
        match ctok {
            0x04 | 0x00 => break,
            0x01 | 0x41 => {
                parse_element(chunk, cursor, end, ctok, subs, depth + 1, out)?;
            }
            0x05 | 0x45 => {
                if let Some(s) = read_inline_value(chunk, cursor, end) {
                    text.push_str(&s);
                }
            }
            0x0d | 0x0e => {
                if let Some(s) = read_substitution(chunk, cursor, end, subs, depth + 1, out) {
                    text.push_str(&s);
                }
            }
            0x0c => {
                parse_template_instance(chunk, cursor, end, depth + 1, out)?;
            }
            0x07 | 0x47 => {
                if *cursor + 2 <= end {
                    if let Some(ch) = read_le_u16(chunk, *cursor).and_then(|c| char::from_u32(u32::from(c))) {
                        text.push(ch);
                    }
                    *cursor += 2;
                }
            }
            0x08 | 0x48 => {
                if *cursor + 4 <= end {
                    let eoff = read_le_u32(chunk, *cursor).unwrap_or(0) as usize;
                    *cursor += 4;
                    let ent = read_chunk_name(chunk, eoff, cursor);
                    text.push_str(decode_xml_entity(&ent));
                }
            }
            0x09 | 0x49 => {
                if *cursor + 4 <= end {
                    let eoff = read_le_u32(chunk, *cursor).unwrap_or(0) as usize;
                    *cursor += 4;
                    let _ = read_chunk_name(chunk, eoff, cursor);
                }
            }
            _ => break,
        }
    }

    out.record_element(&tag_name, &attrs, &text);
    Ok(())
}

fn parse_template_instance(
    chunk: &[u8],
    cursor: &mut usize,
    end: usize,
    depth: usize,
    out: &mut EvtxEventCollector<'_>,
) -> Result<(), String> {
    if depth > MAX_BINXML_DEPTH {
        return Err(String::from("BinXML template depth limit exceeded"));
    }
    if *cursor + 9 > end {
        return Err(String::from("truncated BinXML template instance"));
    }
    // unknown(1), template_id(4), template_def_offset(4)
    let _unknown = chunk[*cursor];
    let _template_id = read_le_u32(chunk, *cursor + 1).unwrap_or(0);
    let def_offset = read_le_u32(chunk, *cursor + 5).unwrap_or(0) as usize;
    *cursor += 9;

    // If the template definition is inline right at `*cursor`, advance past it.
    let (tmpl_body_start, tmpl_body_end) = locate_template_body(chunk, def_offset)?;
    if def_offset == *cursor {
        *cursor = tmpl_body_end;
    }

    if *cursor + 4 > end {
        return Err(String::from("truncated template substitution count"));
    }
    let num_values = read_le_u32(chunk, *cursor).unwrap_or(0) as usize;
    *cursor += 4;
    if num_values > 2048 || *cursor + num_values * 4 > end {
        return Err(String::from("invalid template substitution descriptor table"));
    }

    let mut descriptors: Vec<(usize, u8)> = Vec::with_capacity(num_values);
    for _ in 0..num_values {
        let sz = read_le_u16(chunk, *cursor).unwrap_or(0) as usize;
        let vt = chunk[*cursor + 2];
        descriptors.push((sz, vt));
        *cursor += 4;
    }

    let mut sub_values: Vec<SubValue> = Vec::with_capacity(num_values);
    for (sz, vt) in descriptors {
        if *cursor + sz > end {
            return Err(String::from("truncated template substitution payload"));
        }
        sub_values.push(SubValue {
            val_type: vt,
            chunk_start: *cursor,
            chunk_len: sz,
        });
        *cursor += sz;
    }

    let mut tmpl_cursor = tmpl_body_start;
    parse_binxml_stream(chunk, &mut tmpl_cursor, tmpl_body_end, &sub_values, depth + 1, out)?;
    Ok(())
}

fn locate_template_body(chunk: &[u8], def_offset: usize) -> Result<(usize, usize), String> {
    // TemplateDefinition header: next_offset(4) + template_guid(16) + data_size(4) = 24 bytes
    if def_offset + 24 > chunk.len() {
        return Err(String::from("invalid template definition offset"));
    }
    let data_size = read_le_u32(chunk, def_offset + 20).unwrap_or(0) as usize;
    let body_start = def_offset + 24;
    let body_end = body_start.saturating_add(data_size).min(chunk.len());
    Ok((body_start, body_end))
}

fn read_chunk_name(chunk: &[u8], name_offset: usize, cursor: &mut usize) -> String {
    // Name record layout: next_offset(4) + hash(2) + char_len(2) + utf16le(char_len*2) + nul(2)
    if name_offset + 8 > chunk.len() {
        return String::new();
    }
    let char_len = read_le_u16(chunk, name_offset + 6).unwrap_or(0) as usize;
    let byte_len = char_len.saturating_mul(2);
    let str_start = name_offset + 8;
    let str_end = str_start.saturating_add(byte_len).min(chunk.len());
    let name = decode_utf16le(&chunk[str_start..str_end]);

    // If the name record was stored inline right at `*cursor`, advance `*cursor` past it (+2 NUL).
    if name_offset == *cursor {
        let advance = 8 + byte_len + 2;
        *cursor = (*cursor).saturating_add(advance).min(chunk.len());
    }
    name
}

fn read_inline_value(chunk: &[u8], cursor: &mut usize, end: usize) -> Option<String> {
    if *cursor >= end {
        return None;
    }
    let vt = chunk[*cursor];
    *cursor += 1;
    match vt {
        0x01 => {
            if *cursor + 2 > end {
                return None;
            }
            let char_len = read_le_u16(chunk, *cursor)? as usize;
            *cursor += 2;
            let byte_len = char_len.saturating_mul(2);
            if *cursor + byte_len > end {
                return None;
            }
            let s = decode_utf16le(&chunk[*cursor..*cursor + byte_len]);
            *cursor += byte_len;
            Some(s)
        }
        0x02 => {
            if *cursor + 2 > end {
                return None;
            }
            let len = read_le_u16(chunk, *cursor)? as usize;
            *cursor += 2;
            if *cursor + len > end {
                return None;
            }
            let s = String::from_utf8_lossy(&chunk[*cursor..*cursor + len]).into_owned();
            *cursor += len;
            Some(s)
        }
        _ => {
            let fixed = fixed_value_size(vt)?;
            if *cursor + fixed > end {
                return None;
            }
            let s = format_typed_value(vt, &chunk[*cursor..*cursor + fixed]);
            *cursor += fixed;
            Some(s)
        }
    }
}

fn read_substitution(
    chunk: &[u8],
    cursor: &mut usize,
    end: usize,
    subs: &[SubValue],
    depth: usize,
    out: &mut EvtxEventCollector<'_>,
) -> Option<String> {
    if *cursor + 3 > end {
        return None;
    }
    let sub_id = read_le_u16(chunk, *cursor)? as usize;
    let _expected_type = chunk[*cursor + 2];
    *cursor += 3;

    let sv = subs.get(sub_id)?;
    if sv.val_type == 0x00 || sv.chunk_len == 0 {
        return Some(String::new());
    }
    let slice_end = sv.chunk_start.saturating_add(sv.chunk_len).min(chunk.len());
    if sv.chunk_start >= slice_end {
        return Some(String::new());
    }
    if sv.val_type == 0x21 {
        // Nested BinXML fragment (used by Windows Security.evtx `<EventData>`):
        // All Name/Template offsets inside the nested fragment are chunk-relative, so we MUST
        // pass the enclosing 64 KiB `chunk` with `nested_cur = sv.chunk_start..slice_end`.
        let mut nested_cur = sv.chunk_start;
        let _ = parse_binxml_stream(chunk, &mut nested_cur, slice_end, &[], depth + 1, out);
        return Some(String::new());
    }
    Some(format_typed_value(sv.val_type, &chunk[sv.chunk_start..slice_end]))
}

fn decode_xml_entity(name: &str) -> &str {
    match name {
        "lt" => "<",
        "gt" => ">",
        "amp" => "&",
        "quot" => "\"",
        "apos" => "'",
        _ => "",
    }
}

fn fixed_value_size(vt: u8) -> Option<usize> {
    match vt {
        0x03 | 0x04 => Some(1),
        0x05 | 0x06 => Some(2),
        0x07 | 0x08 | 0x0b | 0x0d | 0x14 => Some(4),
        0x09 | 0x0a | 0x0c | 0x11 | 0x15 => Some(8),
        0x0f | 0x12 => Some(16),
        _ => None,
    }
}

fn format_typed_value(vt: u8, bytes: &[u8]) -> String {
    match vt {
        0x00 => String::new(),
        0x01 => decode_utf16le(bytes).trim_end_matches('\0').to_string(),
        0x02 => String::from_utf8_lossy(bytes).trim_end_matches('\0').to_string(),
        0x03 if !bytes.is_empty() => (bytes[0] as i8).to_string(),
        0x04 if !bytes.is_empty() => bytes[0].to_string(),
        0x05 if bytes.len() >= 2 => i16::from_le_bytes([bytes[0], bytes[1]]).to_string(),
        0x06 if bytes.len() >= 2 => u16::from_le_bytes([bytes[0], bytes[1]]).to_string(),
        0x07 if bytes.len() >= 4 => {
            i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]).to_string()
        }
        0x08 if bytes.len() >= 4 => {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]).to_string()
        }
        0x09 if bytes.len() >= 8 => i64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ])
        .to_string(),
        0x0a if bytes.len() >= 8 => u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ])
        .to_string(),
        0x0d if bytes.len() >= 4 => {
            if u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) != 0 {
                String::from("true")
            } else {
                String::from("false")
            }
        }
        0x0e => encode_hex_lower(bytes),
        0x0f if bytes.len() >= 16 => format_ms_guid(bytes),
        0x11 if bytes.len() >= 8 => {
            let ft = u64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
            filetime_to_unix_ms(ft)
                .map(unix_ms_to_iso_utc)
                .unwrap_or_default()
        }
        0x12 if bytes.len() >= 16 => format_systemtime(bytes),
        0x13 => format_sid(bytes),
        0x14 if bytes.len() >= 4 => {
            let v = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            format!("0x{v:x}")
        }
        0x15 if bytes.len() >= 8 => {
            let v = u64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
            format!("0x{v:x}")
        }
        0x81 => {
            // UTF-16LE string array separated by NUL
            decode_utf16le(bytes)
                .split('\0')
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("; ")
        }
        _ => encode_hex_lower(bytes),
    }
}

fn format_ms_guid(b: &[u8]) -> String {
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!(
        "{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

fn format_systemtime(b: &[u8]) -> String {
    let year = u16::from_le_bytes([b[0], b[1]]);
    let month = u16::from_le_bytes([b[2], b[3]]);
    let day = u16::from_le_bytes([b[6], b[7]]);
    let hour = u16::from_le_bytes([b[8], b[9]]);
    let min = u16::from_le_bytes([b[10], b[11]]);
    let sec = u16::from_le_bytes([b[12], b[13]]);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn format_sid(b: &[u8]) -> String {
    if b.len() < 8 {
        return encode_hex_lower(b);
    }
    let rev = b[0];
    let sub_count = b[1] as usize;
    let auth: u64 = (u64::from(b[2]) << 40)
        | (u64::from(b[3]) << 32)
        | (u64::from(b[4]) << 24)
        | (u64::from(b[5]) << 16)
        | (u64::from(b[6]) << 8)
        | u64::from(b[7]);
    let mut out = format!("S-{rev}-{auth}");
    for i in 0..sub_count {
        let off = 8 + i * 4;
        if off + 4 > b.len() {
            break;
        }
        let sub = u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]);
        out.push('-');
        out.push_str(&sub.to_string());
    }
    out
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let mut u16s = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        u16s.push(u16::from_le_bytes([bytes[i], bytes[i + 1]]));
        i += 2;
    }
    String::from_utf16_lossy(&u16s)
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let capped = &bytes[..bytes.len().min(64)];
    let mut out = String::with_capacity(capped.len() * 2);
    for &b in capped {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn read_le_u16(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 > b.len() {
        return None;
    }
    Some(u16::from_le_bytes([b[off], b[off + 1]]))
}

fn read_le_u32(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 > b.len() {
        return None;
    }
    Some(u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]))
}

fn read_le_u64(b: &[u8], off: usize) -> Option<u64> {
    if off + 8 > b.len() {
        return None;
    }
    Some(u64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ]))
}

/// Helper used by tests to synthesize valid binary `.evtx` files containing real BinXML
/// records (with `<System>` + `<EventData><Data Name="...">`) for end-to-end verification.
#[cfg(test)]
pub mod test_evtx_builder {
    use super::*;
    use crate::time_util::unix_ms_to_filetime;

    pub struct SyntheticEvtxEvent<'a> {
        pub record_id: u64,
        pub timestamp_ms: i64,
        pub event_id: u32,
        pub channel: &'a str,
        pub provider: &'a str,
        pub computer: &'a str,
        pub data: &'a [(&'a str, &'a str)],
    }

    pub fn build_evtx_bytes(events: &[SyntheticEvtxEvent<'_>]) -> Vec<u8> {
        let mut out = vec![0u8; EVTX_FILE_HEADER_SIZE + EVTX_CHUNK_SIZE];
        out[..8].copy_from_slice(EVTX_FILE_MAGIC);
        out[42..44].copy_from_slice(&1u16.to_le_bytes()); // chunk count = 1

        let chunk = &mut out[EVTX_FILE_HEADER_SIZE..];
        chunk[..8].copy_from_slice(EVTX_CHUNK_MAGIC);

        let mut pos = EVTX_CHUNK_HEADER_SIZE;
        for ev in events {
            let rec_start = pos;
            // Reserve 24-byte record header
            let mut body_pos = rec_start + 24;
            // Fragment header: 0x0f, 0x01, 0x01, 0x00
            write_bytes(chunk, &mut body_pos, &[0x0f, 0x01, 0x01, 0x00]);
            // <Event>
            write_open_elem(chunk, &mut body_pos, "Event", &[]);
            // <System>
            write_open_elem(chunk, &mut body_pos, "System", &[]);
            write_empty_elem(chunk, &mut body_pos, "Provider", &[("Name", ev.provider)]);
            write_text_elem(chunk, &mut body_pos, "EventID", &[], &ev.event_id.to_string());
            let iso = unix_ms_to_iso_utc(ev.timestamp_ms);
            write_empty_elem(chunk, &mut body_pos, "TimeCreated", &[("SystemTime", &iso)]);
            write_text_elem(chunk, &mut body_pos, "Channel", &[], ev.channel);
            write_text_elem(chunk, &mut body_pos, "Computer", &[], ev.computer);
            write_bytes(chunk, &mut body_pos, &[0x04]); // </System>
            // <EventData>
            write_open_elem(chunk, &mut body_pos, "EventData", &[]);
            for (k, v) in ev.data {
                write_text_elem(chunk, &mut body_pos, "Data", &[("Name", k)], v);
            }
            write_bytes(chunk, &mut body_pos, &[0x04]); // </EventData>
            write_bytes(chunk, &mut body_pos, &[0x04]); // </Event>
            write_bytes(chunk, &mut body_pos, &[0x00]); // EOF

            let rec_size = (body_pos - rec_start + 4) as u32;
            chunk[rec_start..rec_start + 4].copy_from_slice(&EVTX_RECORD_MAGIC.to_le_bytes());
            chunk[rec_start + 4..rec_start + 8].copy_from_slice(&rec_size.to_le_bytes());
            chunk[rec_start + 8..rec_start + 16].copy_from_slice(&ev.record_id.to_le_bytes());
            let ft = unix_ms_to_filetime(ev.timestamp_ms).unwrap_or(0);
            chunk[rec_start + 16..rec_start + 24].copy_from_slice(&ft.to_le_bytes());
            chunk[body_pos..body_pos + 4].copy_from_slice(&rec_size.to_le_bytes());
            pos = body_pos + 4;
        }
        chunk[48..52].copy_from_slice(&(pos as u32).to_le_bytes());
        let header_crc = crc32_ieee(&[&out[..120]]);
        out[124..128].copy_from_slice(&header_crc.to_le_bytes());
        out
    }

    fn write_bytes(buf: &mut [u8], pos: &mut usize, src: &[u8]) {
        buf[*pos..*pos + src.len()].copy_from_slice(src);
        *pos += src.len();
    }

    fn write_inline_name(buf: &mut [u8], pos: &mut usize, name: &str) {
        let u16s: Vec<u16> = name.encode_utf16().collect();
        write_bytes(buf, pos, &0u32.to_le_bytes()); // next
        write_bytes(buf, pos, &0u16.to_le_bytes()); // hash
        write_bytes(buf, pos, &(u16s.len() as u16).to_le_bytes());
        for c in u16s {
            write_bytes(buf, pos, &c.to_le_bytes());
        }
        write_bytes(buf, pos, &0u16.to_le_bytes()); // NUL
    }

    fn write_inline_utf16_val(buf: &mut [u8], pos: &mut usize, val: &str) {
        let u16s: Vec<u16> = val.encode_utf16().collect();
        write_bytes(buf, pos, &[0x05, 0x01]);
        write_bytes(buf, pos, &(u16s.len() as u16).to_le_bytes());
        for c in u16s {
            write_bytes(buf, pos, &c.to_le_bytes());
        }
    }

    fn write_elem_header(buf: &mut [u8], pos: &mut usize, name: &str, attrs: &[(&str, &str)]) {
        let tok = if attrs.is_empty() { 0x01u8 } else { 0x41u8 };
        write_bytes(buf, pos, &[tok]);
        write_bytes(buf, pos, &0xffffu16.to_le_bytes()); // dep_id
        write_bytes(buf, pos, &0u32.to_le_bytes()); // data_size
        let name_off = (*pos + 4) as u32;
        write_bytes(buf, pos, &name_off.to_le_bytes());
        write_inline_name(buf, pos, name);
        if !attrs.is_empty() {
            let size_pos = *pos;
            write_bytes(buf, pos, &0u32.to_le_bytes());
            let list_start = *pos;
            for (idx, (ak, av)) in attrs.iter().enumerate() {
                let atok = if idx + 1 < attrs.len() { 0x46u8 } else { 0x06u8 };
                write_bytes(buf, pos, &[atok]);
                let aname_off = (*pos + 4) as u32;
                write_bytes(buf, pos, &aname_off.to_le_bytes());
                write_inline_name(buf, pos, ak);
                write_inline_utf16_val(buf, pos, av);
            }
            let list_size = (*pos - list_start) as u32;
            buf[size_pos..size_pos + 4].copy_from_slice(&list_size.to_le_bytes());
        }
    }

    fn write_open_elem(buf: &mut [u8], pos: &mut usize, name: &str, attrs: &[(&str, &str)]) {
        write_elem_header(buf, pos, name, attrs);
        write_bytes(buf, pos, &[0x02]);
    }

    fn write_empty_elem(buf: &mut [u8], pos: &mut usize, name: &str, attrs: &[(&str, &str)]) {
        write_elem_header(buf, pos, name, attrs);
        write_bytes(buf, pos, &[0x03]);
    }

    fn write_text_elem(buf: &mut [u8], pos: &mut usize, name: &str, attrs: &[(&str, &str)], val: &str) {
        write_elem_header(buf, pos, name, attrs);
        write_bytes(buf, pos, &[0x02]);
        write_inline_utf16_val(buf, pos, val);
        write_bytes(buf, pos, &[0x04]);
    }
}

#[cfg(test)]
mod sql_login_tests {
    use super::sql_login_failure;

    #[test]
    fn sql_login_failure_payload_yields_user_and_client() {
        let (user, client) = sql_login_failure(
            "<string>sa</string> <string> Reason: Password did not match.</string> <string> [CLIENT: 10.0.2.17]</string>",
        );
        assert_eq!((user.as_str(), client.as_str()), ("sa", "10.0.2.17"));
        let (_, local) =
            sql_login_failure("<string>sa</string> <string> [CLIENT: <local machine>]</string>");
        assert!(local.is_empty());
    }
}
