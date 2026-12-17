//! Structured streaming parsers for Windows Event XML, JSON/JSONL (Winlogbeat / EvtxECmd /
//! Chainsaw / PowerShell), IIS W3C Extended Logs, Exchange Server CSV logs (HttpProxy,
//! MessageTracking, CmdletInfra, EWS, ActiveSync, SMTP), Windows Event CSV/TSV, and plain lines.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_domain_core::subscription_security_shield::entra_signin_detector::parse_rfc4180_csv_row;
use serde_json::Value;

use crate::evtx_parser::{clean_ip, normalize_windows_event_fields};
use crate::model::{is_private_or_loopback_ip, LogDomain, OnPremEvent};
use crate::time_util::{
    extract_fast_timestamp_ms, parse_flexible_timestamp_ms, parse_w3c_date_time_ms,
};

/// Detected stream text format for line-oriented on-premises logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextLogFormat {
    Unknown,
    WindowsXml,
    JsonLines,
    W3cIis,
    HttpErr,
    ExchangeCsv,
    WindowsEventCsv,
    PlainText,
}

impl TextLogFormat {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::WindowsXml => "windows_xml",
            Self::JsonLines => "jsonl",
            Self::W3cIis => "iis_w3c",
            Self::HttpErr => "httperr",
            Self::ExchangeCsv => "exchange_csv",
            Self::WindowsEventCsv => "windows_csv",
            Self::PlainText => "plain_text",
        }
    }
}

/// Stateful per-stream parser that auto-detects format from header lines and emits [`OnPremEvent`].
#[derive(Clone, Debug)]
pub struct TextStreamParser {
    pub format: TextLogFormat,
    pub source_file: String,
    pub filename_hint: String,
    pub software_banner: String,
    pub version_banner: String,
    pub w3c_fields: Vec<String>,
    pub csv_headers: Vec<String>,
    pub csv_delimiter: u8,
    pub is_exchange_hint: bool,
    pub is_httperr_hint: bool,
    pub recognized_headers: usize,
    pub unmapped_headers: Vec<String>,
    pub parse_warnings: u64,
    pub proxy_header_detected: bool,
    xml_buf: String,
    in_xml_event: bool,
    xml_start_line: u64,
    csv_pending: String,
    csv_pending_start_line: u64,
    non_comment_probe_lines: usize,
    pub line_no: u64,
}

impl TextStreamParser {
    #[must_use]
    pub fn new(source_file: &str, filename_hint: &str) -> Self {
        let low = filename_hint.to_ascii_lowercase();
        let is_httperr_hint = low.contains("httperr");
        let is_exchange_hint = low.contains("msgtrk")
            || low.contains("messagetracking")
            || low.contains("httpproxy")
            || low.contains("cmdlet")
            || low.contains("ews")
            || low.contains("owa")
            || low.contains("ecp")
            || low.contains("exchange")
            || low.contains("smtpreceive")
            || low.contains("smtpsend")
            || low.contains("rca_")
            || low.contains("mapi")
            || low.contains("airsync")
            || low.contains("activesync");
        Self {
            format: TextLogFormat::Unknown,
            source_file: source_file.to_string(),
            filename_hint: low,
            software_banner: String::new(),
            version_banner: String::new(),
            w3c_fields: Vec::new(),
            csv_headers: Vec::new(),
            csv_delimiter: b',',
            is_exchange_hint,
            is_httperr_hint,
            recognized_headers: 0,
            unmapped_headers: Vec::new(),
            parse_warnings: 0,
            proxy_header_detected: false,
            xml_buf: String::new(),
            in_xml_event: false,
            xml_start_line: 0,
            csv_pending: String::new(),
            csv_pending_start_line: 0,
            non_comment_probe_lines: 0,
            line_no: 0,
        }
    }

    #[must_use]
    pub fn detected_version(&self) -> String {
        if !self.software_banner.is_empty() && !self.version_banner.is_empty() {
            return format!("{} (v{})", self.software_banner, self.version_banner);
        }
        if !self.software_banner.is_empty() {
            return self.software_banner.clone();
        }
        match self.format {
            TextLogFormat::HttpErr => String::from("Microsoft HTTP API (HTTPERR)"),
            TextLogFormat::W3cIis => String::from("IIS W3C Extended Log"),
            TextLogFormat::ExchangeCsv => String::from("Exchange Server CSV (2010~SE)"),
            TextLogFormat::WindowsEventCsv => String::from("Windows Event CSV/TSV (EN/KO/Sentinel)"),
            TextLogFormat::WindowsXml => String::from("Windows Event XML"),
            TextLogFormat::JsonLines => String::from("JSON/JSONL (Winlogbeat/ECS/EvtxECmd)"),
            TextLogFormat::PlainText => String::from("Plain Text / Transcript"),
            TextLogFormat::Unknown => String::from("Unknown"),
        }
    }

    fn record_header_coverage(&mut self, headers: &[String]) {
        let mut recognized = 0usize;
        let mut unmapped = Vec::new();
        for h in headers {
            let low = h.trim().to_ascii_lowercase();
            if is_known_header_alias(&low) {
                recognized += 1;
            } else if !low.is_empty() && unmapped.len() < 16 {
                unmapped.push(h.trim().to_string());
            }
            if is_proxy_header_name(&low) {
                self.proxy_header_detected = true;
            }
        }
        self.recognized_headers = recognized;
        self.unmapped_headers = unmapped;
    }

    /// Flush any buffered multi-line CSV or trailing XML record at EOF.
    pub fn flush(&mut self) -> Vec<OnPremEvent> {
        let mut out = Vec::new();
        if !self.csv_pending.is_empty() {
            let pending = std::mem::take(&mut self.csv_pending);
            let ln = self.csv_pending_start_line;
            match self.format {
                TextLogFormat::ExchangeCsv => {
                    if let Some(ev) = parse_exchange_csv_line(
                        &pending,
                        &self.csv_headers,
                        self.csv_delimiter,
                        &self.source_file,
                        ln,
                    ) {
                        out.push(ev);
                    }
                }
                TextLogFormat::WindowsEventCsv => {
                    if let Some(ev) = parse_windows_csv_line(
                        &pending,
                        &self.csv_headers,
                        self.csv_delimiter,
                        &self.source_file,
                        ln,
                    ) {
                        out.push(ev);
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Feed a single decoded line; returns zero or more parsed [`OnPremEvent`] records.
    pub fn feed_line(&mut self, raw_line: &str) -> Vec<OnPremEvent> {
        self.line_no = self.line_no.saturating_add(1);
        let line = raw_line.trim_start_matches('\u{feff}').trim_end_matches(['\r', '\n']);

        // Continue accumulating a multi-line quoted CSV record if open.
        if !self.csv_pending.is_empty() {
            if self.csv_pending.len() < 256 * 1024 {
                self.csv_pending.push('\n');
                self.csv_pending.push_str(line);
            }
            if has_balanced_csv_quotes(&self.csv_pending) {
                let complete = std::mem::take(&mut self.csv_pending);
                let ln = self.csv_pending_start_line;
                return match self.format {
                    TextLogFormat::ExchangeCsv => parse_exchange_csv_line(
                        &complete,
                        &self.csv_headers,
                        self.csv_delimiter,
                        &self.source_file,
                        ln,
                    )
                    .into_iter()
                    .collect(),
                    TextLogFormat::WindowsEventCsv => parse_windows_csv_line(
                        &complete,
                        &self.csv_headers,
                        self.csv_delimiter,
                        &self.source_file,
                        ln,
                    )
                    .into_iter()
                    .collect(),
                    _ => Vec::new(),
                };
            }
            return Vec::new();
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        // Handle multi-line Windows XML `<Event ...> ... </Event>`
        if self.in_xml_event
            || trimmed.starts_with("<Event")
            || trimmed.starts_with("<Events")
            || trimmed.starts_with("<?xml")
        {
            self.format = TextLogFormat::WindowsXml;
            return self.feed_xml_line(trimmed);
        }

        // Handle W3C / HTTPERR / Exchange `#Software:`, `#Version:`, and `#Fields:` directives
        if let Some(rest) = trimmed.strip_prefix("#Software:") {
            let sw = rest.trim();
            self.software_banner = sw.to_string();
            let low = sw.to_ascii_lowercase();
            if low.contains("exchange") {
                self.is_exchange_hint = true;
            }
            if low.contains("http api") {
                self.is_httperr_hint = true;
            }
            return Vec::new();
        }
        if let Some(rest) = trimmed.strip_prefix("#Version:") {
            self.version_banner = rest.trim().to_string();
            return Vec::new();
        }
        if let Some(fields_raw) = trimmed.strip_prefix("#Fields:") {
            let body = fields_raw.trim();
            let body_low = body.to_ascii_lowercase();
            if body.contains(',') && !body_low.contains("cs-uri-stem") && !body_low.contains("s-reason") {
                self.format = TextLogFormat::ExchangeCsv;
                self.csv_headers = body.split(',').map(|s| s.trim().to_string()).collect();
                self.csv_delimiter = b',';
                let hdrs = self.csv_headers.clone();
                self.record_header_coverage(&hdrs);
            } else if body_low.contains("s-reason") || (self.is_httperr_hint && body_low.contains("s-queuename")) {
                self.format = TextLogFormat::HttpErr;
                self.w3c_fields = body.split_whitespace().map(str::to_string).collect();
                let hdrs = self.w3c_fields.clone();
                self.record_header_coverage(&hdrs);
            } else {
                self.format = TextLogFormat::W3cIis;
                self.w3c_fields = body.split_whitespace().map(str::to_string).collect();
                let hdrs = self.w3c_fields.clone();
                self.record_header_coverage(&hdrs);
            }
            return Vec::new();
        }
        if trimmed.starts_with('#') {
            return Vec::new();
        }

        // Auto-detect on first non-comment lines (allow up to 32 banner lines before locking into PlainText)
        if self.format == TextLogFormat::Unknown
            || (self.format == TextLogFormat::PlainText && self.non_comment_probe_lines < 32)
        {
            self.non_comment_probe_lines += 1;
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                self.format = TextLogFormat::JsonLines;
            } else if is_exchange_csv_header(trimmed) {
                self.format = TextLogFormat::ExchangeCsv;
                self.csv_delimiter = if trimmed.contains('\t') && !trimmed.contains(',') {
                    b'\t'
                } else {
                    b','
                };
                self.csv_headers = split_row(trimmed, self.csv_delimiter);
                let hdrs = self.csv_headers.clone();
                self.record_header_coverage(&hdrs);
                return Vec::new();
            } else if is_windows_event_csv_header(trimmed) {
                self.format = TextLogFormat::WindowsEventCsv;
                self.csv_delimiter = if trimmed.contains('\t') && !trimmed.contains(',') {
                    b'\t'
                } else {
                    b','
                };
                self.csv_headers = split_row(trimmed, self.csv_delimiter);
                let hdrs = self.csv_headers.clone();
                self.record_header_coverage(&hdrs);
                return Vec::new();
            } else if self.format == TextLogFormat::Unknown {
                self.format = TextLogFormat::PlainText;
            }
        }

        match self.format {
            TextLogFormat::JsonLines => parse_json_line(trimmed, &self.source_file, self.line_no),
            TextLogFormat::W3cIis => {
                parse_w3c_line(trimmed, &self.w3c_fields, self.is_exchange_hint, &self.source_file, self.line_no)
                    .into_iter()
                    .collect()
            }
            TextLogFormat::HttpErr => {
                parse_httperr_line(trimmed, &self.w3c_fields, &self.source_file, self.line_no)
                    .into_iter()
                    .collect()
            }
            TextLogFormat::ExchangeCsv => {
                if !has_balanced_csv_quotes(trimmed) && self.csv_delimiter == b',' {
                    self.csv_pending = trimmed.to_string();
                    self.csv_pending_start_line = self.line_no;
                    return Vec::new();
                }
                parse_exchange_csv_line(trimmed, &self.csv_headers, self.csv_delimiter, &self.source_file, self.line_no)
                    .into_iter()
                    .collect()
            }
            TextLogFormat::WindowsEventCsv => {
                if !has_balanced_csv_quotes(trimmed) && self.csv_delimiter == b',' {
                    self.csv_pending = trimmed.to_string();
                    self.csv_pending_start_line = self.line_no;
                    return Vec::new();
                }
                parse_windows_csv_line(trimmed, &self.csv_headers, self.csv_delimiter, &self.source_file, self.line_no)
                    .into_iter()
                    .collect()
            }
            TextLogFormat::WindowsXml => self.feed_xml_line(trimmed),
            TextLogFormat::PlainText | TextLogFormat::Unknown => {
                parse_plain_line(
                    trimmed,
                    self.is_exchange_hint,
                    &self.source_file,
                    &self.filename_hint,
                    self.line_no,
                )
                .into_iter()
                .collect()
            }
        }
    }

    fn feed_xml_line(&mut self, trimmed: &str) -> Vec<OnPremEvent> {
        let mut out = Vec::new();
        // Handle multiple `<Event>...</Event>` blocks on one line as well as multi-line XML.
        if !self.in_xml_event {
            if let Some(start_idx) = trimmed.find("<Event") {
                if trimmed[start_idx..].starts_with("<Events") {
                    if let Some(inner) = trimmed[start_idx + 7..].find("<Event") {
                        let actual = start_idx + 7 + inner;
                        self.in_xml_event = true;
                        self.xml_start_line = self.line_no;
                        self.xml_buf.clear();
                        self.xml_buf.push_str(&trimmed[actual..]);
                    }
                } else {
                    self.in_xml_event = true;
                    self.xml_start_line = self.line_no;
                    self.xml_buf.clear();
                    self.xml_buf.push_str(&trimmed[start_idx..]);
                }
            }
        } else {
            if self.xml_buf.len() < 512 * 1024 {
                self.xml_buf.push('\n');
                self.xml_buf.push_str(trimmed);
            }
        }

        while self.in_xml_event {
            let Some(end_idx) = self.xml_buf.find("</Event>") else {
                break;
            };
            let block_end = end_idx + "</Event>".len();
            let block = self.xml_buf[..block_end].to_string();
            let remainder = self.xml_buf[block_end..].to_string();
            if let Some(ev) = parse_windows_xml_event(&block, &self.source_file, self.xml_start_line) {
                out.push(ev);
            }
            if let Some(next_start) = remainder.find("<Event") {
                if !remainder[next_start..].starts_with("<Events") {
                    self.xml_buf = remainder[next_start..].to_string();
                    self.xml_start_line = self.line_no;
                    continue;
                }
            }
            self.xml_buf.clear();
            self.in_xml_event = false;
        }
        out
    }
}

/// Parse one `<Event ...>...</Event>` XML block from `wevtutil` or Event Viewer XML export.
#[must_use]
pub fn parse_windows_xml_event(xml: &str, source_file: &str, line_no: u64) -> Option<OnPremEvent> {
    let event_id = extract_xml_tag_text(xml, "EventID").and_then(|s| s.trim().parse::<u32>().ok());
    let record_id = extract_xml_tag_text(xml, "EventRecordID").and_then(|s| s.trim().parse::<u64>().ok());
    let channel = extract_xml_tag_text(xml, "Channel").unwrap_or_default();
    let computer = extract_xml_tag_text(xml, "Computer").unwrap_or_default();
    let provider = extract_xml_tag_attr(xml, "Provider", "Name").unwrap_or_default();
    let time_str = extract_xml_tag_attr(xml, "TimeCreated", "SystemTime").unwrap_or_default();
    let ts_ms = parse_flexible_timestamp_ms(&time_str).unwrap_or(0);

    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut raw_parts: Vec<String> = Vec::new();

    // Parse `<Data Name="Key">Value</Data>` pairs
    let mut scan = xml;
    let mut idx = 0usize;
    while let Some(pos) = scan.find("<Data") {
        let after = &scan[pos + 5..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let header = &after[..gt];
        if header.ends_with('/') {
            scan = &after[gt + 1..];
            continue;
        }
        let body_and_rest = &after[gt + 1..];
        let Some(close_pos) = body_and_rest.find("</Data>") else {
            break;
        };
        let val = decode_xml_entities(body_and_rest[..close_pos].trim());
        let name = extract_attr_value(header, "Name").unwrap_or_else(|| {
            idx += 1;
            format!("Data{idx}")
        });
        if !val.is_empty() && val != "-" {
            if raw_parts.len() < 48 {
                raw_parts.push(format!("{name}={val}"));
            }
            fields.insert(name, val);
        }
        scan = &body_and_rest[close_pos + "</Data>".len()..];
    }

    // Parse `<UserData>` leaf tags as fallback
    if let Some(ud_start) = xml.find("<UserData>") {
        if let Some(ud_end) = xml[ud_start..].find("</UserData>") {
            let ud_slice = &xml[ud_start + 10..ud_start + ud_end];
            for tag in [
                "User",
                "Address",
                "TargetUserName",
                "SubjectUserName",
                "BackupPath",
                "Channel",
                "SessionID",
                "Param1",
                "Param2",
                "Param3",
            ] {
                if let Some(v) = extract_xml_tag_text(ud_slice, tag) {
                    let clean = decode_xml_entities(v.trim());
                    if !clean.is_empty() {
                        fields.entry(tag.to_string()).or_insert(clean);
                    }
                }
            }
        }
    }

    if event_id.is_none() && channel.is_empty() && fields.is_empty() {
        return None;
    }

    let pointer = record_id
        .map(|r| format!("EventRecordID:{r} (L{line_no})"))
        .unwrap_or_else(|| format!("L{line_no}"));

    let mut ev = OnPremEvent {
        timestamp_ms: ts_ms,
        channel,
        provider,
        computer,
        event_id,
        record_id,
        fields,
        raw_excerpt: truncate_str(&raw_parts.join(" | "), 1200),
        source_file: source_file.to_string(),
        source_pointer: pointer,
        ..OnPremEvent::default()
    };
    normalize_windows_event_fields(&mut ev);
    Some(ev)
}

fn extract_xml_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = xml.find(&open)?;
    let rest = &xml[start + open.len()..];
    let first = rest.as_bytes().first().copied()?;
    if first != b'>' && first != b' ' && first != b'\t' && first != b'\r' && first != b'\n' {
        return None;
    }
    let gt = rest.find('>')?;
    if rest[..gt].ends_with('/') {
        return None;
    }
    let content = &rest[gt + 1..];
    let end = content.find(&close)?;
    Some(decode_xml_entities(&content[..end]))
}

fn extract_xml_tag_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = xml.find(&open)?;
    let rest = &xml[start + open.len()..];
    let gt = rest.find('>')?;
    extract_attr_value(&rest[..gt], attr)
}

fn extract_attr_value(header: &str, attr: &str) -> Option<String> {
    for quote in ['\'', '"'] {
        let needle = format!("{attr}={quote}");
        if let Some(pos) = header.find(&needle) {
            let after = &header[pos + needle.len()..];
            if let Some(end) = after.find(quote) {
                return Some(decode_xml_entities(&after[..end]));
            }
        }
    }
    None
}

fn decode_xml_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#xD;", "\r")
        .replace("&#xA;", "\n")
        .replace("&#13;", "\r")
        .replace("&#10;", "\n")
        .replace("&amp;", "&")
}

/// Parse one JSON / JSONL line (Winlogbeat, EvtxECmd, Chainsaw, PowerShell, or Exchange JSON).
fn parse_json_line(line: &str, source_file: &str, line_no: u64) -> Vec<OnPremEvent> {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(|item| json_value_to_event(item, source_file, line_no))
            .collect();
    }
    for key in ["records", "events", "value", "Events"] {
        if let Some(arr) = val.get(key).and_then(Value::as_array) {
            return arr
                .iter()
                .filter_map(|item| json_value_to_event(item, source_file, line_no))
                .collect();
        }
    }
    json_value_to_event(&val, source_file, line_no).into_iter().collect()
}

fn json_value_to_event(v: &Value, source_file: &str, line_no: u64) -> Option<OnPremEvent> {
    let obj = v.as_object()?;

    // Native Round-2 ingestion for read-only PowerShell live triage snapshots (`fdai.triage.v1`)
    if obj.get("schema").and_then(Value::as_str) == Some("fdai.triage.v1") {
        let ts_ms = obj
            .get("timestamp_utc")
            .and_then(Value::as_str)
            .and_then(parse_flexible_timestamp_ms)
            .unwrap_or(0);
        let mut fields = BTreeMap::new();
        for (k, val) in obj {
            if let Some(s) = scalar_to_string(val) {
                fields.insert(k.clone(), s);
            }
        }
        let host = obj
            .get("host")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let actor = obj
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let source_ip = obj
            .get("source_ip")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let target_object = obj
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let detail = obj
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        return Some(OnPremEvent {
            timestamp_ms: ts_ms,
            domain: Some(LogDomain::WindowsEvent),
            channel: String::from("fdai-triage"),
            provider: String::from("FDAI-Live-Triage"),
            computer: host,
            actor,
            source_ip,
            target_object,
            fields,
            raw_excerpt: truncate_str(&detail, 1200),
            source_file: source_file.to_string(),
            source_pointer: format!("L{line_no}"),
            ..OnPremEvent::default()
        });
    }

    let mut ev = OnPremEvent {
        source_file: source_file.to_string(),
        source_pointer: format!("L{line_no}"),
        ..OnPremEvent::default()
    };

    // Timestamp extraction across Winlogbeat, Elastic ECS, Sentinel, Event Viewer JSON, EvtxECmd, Exchange JSON
    let ts_str = json_str_any(
        v,
        &[
            "/Event/System/TimeCreated/@SystemTime",
            "/Event/System/TimeCreated/SystemTime",
            "/@timestamp",
            "/TimeGenerated",
            "/TimeCreated",
            "/timeCreated",
            "/timestamp",
            "/Timestamp",
            "/DateTime",
            "/date-time",
        ],
    );
    ev.timestamp_ms = ts_str
        .as_deref()
        .and_then(parse_flexible_timestamp_ms)
        .unwrap_or(0);

    ev.event_id = json_u32_any(
        v,
        &[
            "/Event/System/EventID/#text",
            "/Event/System/EventID",
            "/winlog/event_id",
            "/event/code",
            "/EventId",
            "/EventID",
            "/Id",
            "/event_id",
        ],
    );
    ev.record_id = json_u64_any(
        v,
        &[
            "/Event/System/EventRecordID",
            "/winlog/record_id",
            "/EventRecordId",
            "/RecordId",
            "/RecordNumber",
        ],
    );
    if let Some(rid) = ev.record_id {
        ev.source_pointer = format!("EventRecordID:{rid} (L{line_no})");
    }

    ev.channel = json_str_any(
        v,
        &[
            "/Event/System/Channel",
            "/winlog/channel",
            "/Channel",
            "/LogName",
            "/channel",
        ],
    )
    .unwrap_or_default();
    ev.provider = json_str_any(
        v,
        &[
            "/Event/System/Provider/@Name",
            "/Event/System/Provider/Name",
            "/winlog/provider_name",
            "/event/provider",
            "/Provider",
            "/ProviderName",
            "/EventSourceName",
        ],
    )
    .unwrap_or_default();
    ev.computer = json_str_any(
        v,
        &[
            "/Event/System/Computer",
            "/winlog/computer_name",
            "/host/hostname",
            "/host/name",
            "/Computer",
            "/MachineName",
            "/computer",
        ],
    )
    .unwrap_or_default();

    // Elastic ECS direct field mappings
    if let Some(src_ip) = json_str_any(v, &["/source/ip", "/client/ip", "/IpAddress"]) {
        ev.source_ip = clean_ip(&src_ip);
    }
    if let Some(user) = json_str_any(v, &["/user/name", "/Account"]) {
        ev.actor = user;
    }
    if let Some(proc_exe) = json_str_any(v, &["/process/executable", "/NewProcessName"]) {
        ev.process_name = proc_exe;
    }
    if let Some(parent_exe) = json_str_any(v, &["/process/parent/executable", "/ParentProcessName"]) {
        ev.parent_process = parent_exe;
    }
    if let Some(cmd) = json_str_any(v, &["/process/command_line", "/CommandLine"]) {
        ev.command_line = cmd;
    }

    // Flatten EventData / winlog.event_data / top-level scalar fields
    for ptr in ["/Event/EventData", "/winlog/event_data", "/EventData", "/event_data"] {
        if let Some(ed) = v.pointer(ptr).and_then(Value::as_object) {
            for (k, val) in ed {
                if let Some(s) = scalar_to_string(val) {
                    ev.fields.insert(k.clone(), s);
                }
            }
        }
    }
    for (k, val) in obj {
        if let Some(s) = scalar_to_string(val) {
            ev.fields.entry(k.clone()).or_insert(s);
        }
    }

    // Check if Exchange / IIS fields are present in JSON
    if let Some(uri) = json_str_any(v, &["/cs-uri-stem", "/UrlStem", "/Uri", "/http_uri"]) {
        ev.http_uri = uri;
        ev.http_query = json_str_any(v, &["/cs-uri-query", "/UrlQuery", "/Query"]).unwrap_or_default();
        ev.http_method = json_str_any(v, &["/cs-method", "/Method", "/HttpMethod"]).unwrap_or_default();
        ev.http_status = json_u32_any(v, &["/sc-status", "/HttpStatus", "/StatusCode"]).map(|x| x as u16);
        ev.user_agent = json_str_any(v, &["/cs(User-Agent)", "/UserAgent"]).unwrap_or_default();
        ev.domain = Some(if is_exchange_uri(&ev.http_uri) {
            LogDomain::ExchangeServer
        } else {
            LogDomain::IisW3c
        });
    }

    ev.raw_excerpt = truncate_str(&v.to_string(), 1200);
    crate::parsers_multi_os::enrich_json_multi_os(obj, &mut ev);
    normalize_windows_event_fields(&mut ev);
    Some(ev)
}

/// Extract the true client IP behind reverse proxies (`X-Forwarded-For`, `Original-IP`, etc.).
/// Returns `(effective_client_ip, proxy_ip)`.
fn resolve_proxied_client_ip(direct_ip: &str, forwarded_raw: Option<&str>) -> (String, String) {
    let direct = clean_ip(direct_ip);
    if let Some(fwd) = forwarded_raw {
        // X-Forwarded-For may contain comma-separated chain `client, proxy1, proxy2` (or `+` encoded spaces)
        let mut first_valid = String::new();
        let mut first_public = String::new();
        for tok in fwd.split([',', ';', '+']) {
            let ip = clean_ip(tok);
            if ip.is_empty() {
                continue;
            }
            if first_valid.is_empty() {
                first_valid = ip.clone();
            }
            if first_public.is_empty() && !is_private_or_loopback_ip(&ip) {
                first_public = ip;
                break;
            }
        }
        let chosen = if !first_public.is_empty() {
            first_public
        } else {
            first_valid
        };
        if !chosen.is_empty() && chosen != direct {
            return (chosen, direct);
        }
    }
    (direct, String::new())
}

/// Parse one IIS / Exchange W3C Extended Log data line using active `#Fields:` columns.
fn parse_w3c_line(
    line: &str,
    fields: &[String],
    is_exchange_hint: bool,
    source_file: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    if fields.is_empty() {
        return None;
    }
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 3 {
        return None;
    }
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut has_referer_col = false;
    for (i, f) in fields.iter().enumerate() {
        let key_lc = f.to_ascii_lowercase();
        if key_lc == "cs(referer)" || key_lc == "referer" {
            has_referer_col = true;
        }
        if let Some(&val) = cols.get(i) {
            if val != "-" && !val.is_empty() {
                if key_lc == "cs(referer)" {
                    map.insert(String::from("referer"), val.to_string());
                }
                map.insert(key_lc, val.to_string());
            }
        }
    }
    if has_referer_col {
        map.insert(String::from("__has_referer_col"), String::from("1"));
    }
    let date_s = map.get("date").map(String::as_str).unwrap_or("");
    let time_s = map.get("time").map(String::as_str).unwrap_or("");
    let ts_ms = parse_w3c_date_time_ms(date_s, time_s)
        .or_else(|| map.get("date-time").and_then(|s| parse_flexible_timestamp_ms(s)))
        .unwrap_or(0);

    let uri = map
        .get("cs-uri-stem")
        .or_else(|| map.get("cs-uri"))
        .cloned()
        .unwrap_or_default();
    let query = map.get("cs-uri-query").cloned().unwrap_or_default();
    let method = map.get("cs-method").cloned().unwrap_or_default();
    let status = map.get("sc-status").and_then(|s| s.parse::<u16>().ok());
    let substatus = map.get("sc-substatus").and_then(|s| s.parse::<u16>().ok());
    let win32_status = map.get("sc-win32-status").and_then(|s| s.parse::<u32>().ok());
    let sc_bytes = map.get("sc-bytes").and_then(|s| s.parse::<u64>().ok());
    let cs_bytes = map.get("cs-bytes").and_then(|s| s.parse::<u64>().ok());
    let time_taken_ms = map.get("time-taken").and_then(|s| s.parse::<u64>().ok());

    let direct_ip = map.get("c-ip").map(String::as_str).unwrap_or("");
    let forwarded = map
        .get("x-forwarded-for")
        .or_else(|| map.get("cs(x-forwarded-for)"))
        .or_else(|| map.get("original-ip"))
        .or_else(|| map.get("originalclientip"))
        .or_else(|| map.get("true-client-ip"))
        .or_else(|| map.get("x-real-ip"))
        .or_else(|| map.get("client-ip"))
        .or_else(|| map.get("cf-connecting-ip"))
        .map(String::as_str);
    let (source_ip, proxy_ip) = resolve_proxied_client_ip(direct_ip, forwarded);

    let actor = map.get("cs-username").cloned().unwrap_or_default();
    let user_agent = map
        .get("cs(user-agent)")
        .map(|s| s.replace('+', " "))
        .unwrap_or_default();
    let computer = map
        .get("s-computername")
        .or_else(|| map.get("s-sitename"))
        .or_else(|| map.get("s-ip"))
        .cloned()
        .unwrap_or_default();

    let domain = if is_exchange_hint || is_exchange_uri(&uri) || is_exchange_uri(&query) {
        LogDomain::ExchangeServer
    } else {
        LogDomain::IisW3c
    };

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        domain: Some(domain),
        channel: String::from("IIS-W3C"),
        provider: String::from("Microsoft-IIS"),
        computer,
        actor,
        source_ip,
        proxy_ip,
        http_method: method,
        http_uri: uri.clone(),
        http_query: query,
        http_status: status,
        http_substatus: substatus,
        win32_status,
        sc_bytes,
        cs_bytes,
        time_taken_ms,
        user_agent,
        target_object: uri,
        fields: map,
        raw_excerpt: truncate_str(line, 1200),
        source_file: source_file.to_string(),
        source_pointer: format!("L{line_no}"),
        ..OnPremEvent::default()
    })
}

/// Parse one Windows HTTP.sys Kernel Error Log (`HTTPERR\httperr*.log`) row.
/// Supports HTTP API 1.0/2.0 across Windows Server 2008~2025 (with or without `streamid`).
fn parse_httperr_line(
    line: &str,
    fields: &[String],
    source_file: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    if fields.is_empty() {
        return None;
    }
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 4 {
        return None;
    }
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for (i, f) in fields.iter().enumerate() {
        if let Some(&val) = cols.get(i) {
            if val != "-" && !val.is_empty() {
                map.insert(f.to_ascii_lowercase(), val.to_string());
            }
        }
    }
    let date_s = map.get("date").map(String::as_str).unwrap_or("");
    let time_s = map.get("time").map(String::as_str).unwrap_or("");
    let ts_ms = parse_w3c_date_time_ms(date_s, time_s).unwrap_or(0);

    let source_ip = clean_ip(map.get("c-ip").map(String::as_str).unwrap_or(""));
    let s_ip = map.get("s-ip").map(String::as_str).unwrap_or("");
    let s_port = map.get("s-port").map(String::as_str).unwrap_or("");
    let computer = if !s_ip.is_empty() && !s_port.is_empty() {
        format!("{s_ip}:{s_port}")
    } else if !s_ip.is_empty() {
        s_ip.to_string()
    } else {
        map.get("s-siteid").cloned().unwrap_or_default()
    };
    let method = map.get("cs-method").cloned().unwrap_or_default();
    let raw_uri = map.get("cs-uri").cloned().unwrap_or_default();
    let (uri, query) = match raw_uri.split_once('?') {
        Some((u, q)) => (u.to_string(), q.to_string()),
        None => (raw_uri, String::new()),
    };
    let status = map.get("sc-status").and_then(|s| s.parse::<u16>().ok());
    let reason = map.get("s-reason").cloned().unwrap_or_default();
    let queue = map.get("s-queuename").cloned().unwrap_or_default();

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        domain: Some(LogDomain::HttpErr),
        channel: String::from("HTTPERR"),
        provider: String::from("Microsoft-HTTPAPI"),
        computer,
        source_ip,
        http_method: method,
        http_uri: uri.clone(),
        http_query: query,
        http_status: status,
        httperr_reason: reason.clone(),
        httperr_queue: queue,
        status_code: reason.clone(),
        target_object: if !uri.is_empty() { uri } else { reason },
        fields: map,
        raw_excerpt: truncate_str(line, 1200),
        source_file: source_file.to_string(),
        source_pointer: format!("L{line_no}"),
        ..OnPremEvent::default()
    })
}

/// Parse one Exchange Server CSV log line (`HttpProxy`, `MessageTracking`, `CmdletInfra`, `EWS`,
/// `MAPI`/`RCA`, `ActiveSync`, `SmtpReceive`/`FrontendTransport`, `AdminAuditLog`).
fn parse_exchange_csv_line(
    line: &str,
    headers: &[String],
    delim: u8,
    source_file: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    if headers.is_empty() {
        return None;
    }
    let cells = split_row(line, delim);
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for (i, h) in headers.iter().enumerate() {
        if let Some(v) = cells.get(i) {
            let trimmed = v.trim();
            if !trimmed.is_empty() && trimmed != "-" {
                map.insert(h.trim().to_ascii_lowercase(), trimmed.to_string());
            }
        }
    }
    let get_any = |keys: &[&str]| -> String {
        for &k in keys {
            if let Some(v) = map.get(k) {
                return v.clone();
            }
        }
        String::new()
    };

    let ts_raw = get_any(&["datetime", "date-time", "timestamp", "time", "start-time", "rundate"]);
    let ts_ms = parse_flexible_timestamp_ms(&ts_raw)
        .or_else(|| extract_fast_timestamp_ms(line))
        .unwrap_or(0);

    let computer = get_any(&[
        "server-hostname",
        "serverhostname",
        "servername",
        "originatingserver",
        "server-ip",
        "local-endpoint",
        "machinename",
    ]);
    let actor = get_any(&[
        "authenticateduser",
        "anchormailbox",
        "sender-address",
        "caller",
        "user",
        "username",
        "mailbox",
        "logonuserdn",
    ]);
    let target_user = get_any(&["recipient-address", "targetmailbox", "objectmodified", "target"]);
    let direct_ip = get_any(&[
        "clientipaddress",
        "client-ip",
        "remote-endpoint",
        "c-ip",
        "clientip",
    ]);
    let fwd_ip = get_any(&[
        "x-forwarded-for",
        "original-client-ip",
        "originalclientip",
        "true-client-ip",
    ]);
    let (source_ip, proxy_ip) = resolve_proxied_client_ip(
        &direct_ip,
        if fwd_ip.is_empty() { None } else { Some(fwd_ip.as_str()) },
    );

    let http_uri = get_any(&["urlstem", "cs-uri-stem", "uri", "requestpath", "soapaction"]);
    let http_query = get_any(&["urlquery", "cs-uri-query", "query"]);
    let http_method = get_any(&["httpmethod", "cs-method", "method", "action", "event"]);
    let http_status = get_any(&["httpstatus", "sc-status", "statuscode", "errorcode"])
        .parse::<u16>()
        .ok();
    let sc_bytes = get_any(&["responsesize", "total-bytes", "sc-bytes", "bytes-sent"])
        .parse::<u64>()
        .ok();
    let cs_bytes = get_any(&["requestsize", "cs-bytes", "bytes-received"])
        .parse::<u64>()
        .ok();
    let time_taken_ms = get_any(&["totalrequesttime", "time-taken", "latency", "totalelapsedtime"])
        .parse::<u64>()
        .ok();
    let user_agent = get_any(&["useragent", "cs(user-agent)", "clientinfo"]);
    let cmdlet = get_any(&[
        "cmdlet",
        "cmdletname",
        "command",
        "parameters",
        "cmdletparameters",
        "genericinfo",
        "genericerrors",
        "data",
        "event-id",
        "message-subject",
    ]);
    let target = if !http_uri.is_empty() {
        http_uri.clone()
    } else if !cmdlet.is_empty() {
        cmdlet.clone()
    } else {
        target_user.clone()
    };

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        domain: Some(LogDomain::ExchangeServer),
        channel: String::from("Exchange-CSV"),
        provider: String::from("Microsoft-Exchange-Server"),
        computer,
        actor,
        target_user,
        source_ip,
        proxy_ip,
        http_method,
        http_uri,
        http_query,
        http_status,
        sc_bytes,
        cs_bytes,
        time_taken_ms,
        user_agent,
        command_line: cmdlet,
        target_object: target,
        fields: map,
        raw_excerpt: truncate_str(line, 1200),
        source_file: source_file.to_string(),
        source_pointer: format!("L{line_no}"),
        ..OnPremEvent::default()
    })
}

/// Parse one Windows Event Viewer / EvtxECmd / PowerShell `Export-Csv` event row.
fn parse_windows_csv_line(
    line: &str,
    headers: &[String],
    delim: u8,
    source_file: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    if headers.is_empty() {
        return None;
    }
    let cells = split_row(line, delim);
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    for (i, h) in headers.iter().enumerate() {
        if let Some(v) = cells.get(i) {
            let trimmed = v.trim();
            if !trimmed.is_empty() && trimmed != "-" {
                fields.insert(h.trim().to_string(), trimmed.to_string());
            }
        }
    }
    let get_ci = |keys: &[&str]| -> String {
        for &k in keys {
            if let Some((_, v)) = fields.iter().find(|(fk, _)| fk.eq_ignore_ascii_case(k)) {
                return v.clone();
            }
        }
        String::new()
    };

    let ts_raw = get_ci(&[
        "TimeCreated",
        "Date and Time",
        "날짜 및 시간",
        "Timestamp",
        "UtcTime",
        "TimeGenerated",
    ]);
    let ts_ms = parse_flexible_timestamp_ms(&ts_raw)
        .or_else(|| extract_fast_timestamp_ms(line))
        .unwrap_or(0);
    let event_id = get_ci(&["EventId", "EventID", "Event ID", "이벤트 ID", "Id"])
        .parse::<u32>()
        .ok();
    let record_id = get_ci(&["RecordNumber", "EventRecordId", "RecordId"])
        .parse::<u64>()
        .ok();
    let channel = get_ci(&["Channel", "LogName", "Log", "로그 이름"]);
    let provider = get_ci(&["Provider", "ProviderName", "Source", "원본", "EventSourceName"]);
    let computer = get_ci(&["Computer", "MachineName", "Host", "컴퓨터"]);

    // EvtxECmd embeds JSON in `Payload`; Microsoft Sentinel `SecurityEvent` embeds XML in `EventData`;
    // Korean Event Viewer puts body in the unnamed trailing column or `Message` / `설명`.
    let payload_str = get_ci(&["Payload", "PayloadData1", "EventData", "Message", "설명", ""]);
    if payload_str.trim_start().starts_with('{') {
        if let Ok(pv) = serde_json::from_str::<Value>(&payload_str) {
            if let Some(ed) = pv.pointer("/EventData/Data").and_then(Value::as_array) {
                for item in ed {
                    if let (Some(k), Some(v)) = (
                        item.get("@Name").and_then(Value::as_str),
                        item.get("#text").and_then(Value::as_str),
                    ) {
                        fields.entry(k.to_string()).or_insert_with(|| v.to_string());
                    }
                }
            }
        }
    } else if payload_str.contains("<Data Name=") {
        extract_embedded_xml_data_fields(&payload_str, &mut fields);
    }

    let mut ev = OnPremEvent {
        timestamp_ms: ts_ms,
        channel,
        provider,
        computer,
        event_id,
        record_id,
        fields,
        raw_excerpt: truncate_str(line, 1200),
        source_file: source_file.to_string(),
        source_pointer: record_id
            .map(|r| format!("EventRecordID:{r} (L{line_no})"))
            .unwrap_or_else(|| format!("L{line_no}")),
        ..OnPremEvent::default()
    };
    normalize_windows_event_fields(&mut ev);
    Some(ev)
}

fn extract_embedded_xml_data_fields(xml: &str, fields: &mut BTreeMap<String, String>) {
    let mut rest = xml;
    while let Some(pos) = rest.find("<Data") {
        let after = &rest[pos..];
        let Some(gt) = after.find('>') else { break };
        let open_tag = &after[..gt];
        let name = extract_attr_value(open_tag, "Name");
        let body = &after[gt + 1..];
        let Some(close) = body.find("</Data>") else { break };
        let val = decode_xml_entities(body[..close].trim());
        if let Some(k) = name {
            if !val.is_empty() && val != "-" {
                fields.entry(k).or_insert(val);
            }
        }
        rest = &body[close + 7..];
    }
}

fn parse_plain_line(
    line: &str,
    is_exchange_hint: bool,
    source_file: &str,
    filename_hint: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    if let Some(ev) =
        crate::parsers_multi_os::parse_multi_os_line(line, source_file, filename_hint, line_no)
    {
        return Some(ev);
    }
    let ts_ms = extract_fast_timestamp_ms(line).unwrap_or(0);
    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        domain: Some(if is_exchange_hint {
            LogDomain::ExchangeServer
        } else {
            LogDomain::GenericOnPrem
        }),
        command_line: line.to_string(),
        raw_excerpt: truncate_str(line, 1200),
        source_file: source_file.to_string(),
        source_pointer: format!("L{line_no}"),
        ..OnPremEvent::default()
    })
}

fn has_balanced_csv_quotes(s: &str) -> bool {
    let mut count = 0usize;
    for b in s.bytes() {
        if b == b'"' {
            count += 1;
        }
    }
    count.is_multiple_of(2)
}

fn is_proxy_header_name(low: &str) -> bool {
    matches!(
        low,
        "x-forwarded-for"
            | "cs(x-forwarded-for)"
            | "original-ip"
            | "originalclientip"
            | "original-client-ip"
            | "true-client-ip"
            | "x-real-ip"
            | "cf-connecting-ip"
    )
}

fn is_known_header_alias(low: &str) -> bool {
    matches!(
        low,
        "date"
            | "time"
            | "date-time"
            | "datetime"
            | "timestamp"
            | "timecreated"
            | "timegenerated"
            | "date and time"
            | "날짜 및 시간"
            | "c-ip"
            | "c-port"
            | "s-ip"
            | "s-port"
            | "s-sitename"
            | "s-computername"
            | "s-siteid"
            | "s-reason"
            | "s-queuename"
            | "cs-method"
            | "cs-uri"
            | "cs-uri-stem"
            | "cs-uri-query"
            | "cs-username"
            | "cs-version"
            | "cs-host"
            | "cs(user-agent)"
            | "cs(referer)"
            | "cs(cookie)"
            | "cs(x-forwarded-for)"
            | "x-forwarded-for"
            | "original-ip"
            | "originalclientip"
            | "original-client-ip"
            | "true-client-ip"
            | "x-real-ip"
            | "sc-status"
            | "sc-substatus"
            | "sc-win32-status"
            | "sc-bytes"
            | "cs-bytes"
            | "time-taken"
            | "streamid"
            | "clientipaddress"
            | "client-ip"
            | "remote-endpoint"
            | "local-endpoint"
            | "server-hostname"
            | "serverhostname"
            | "servername"
            | "authenticateduser"
            | "anchormailbox"
            | "sender-address"
            | "recipient-address"
            | "urlstem"
            | "urlquery"
            | "httpmethod"
            | "httpstatus"
            | "useragent"
            | "soapaction"
            | "genericinfo"
            | "genericerrors"
            | "cmdlet"
            | "cmdletname"
            | "command"
            | "parameters"
            | "cmdletparameters"
            | "event-id"
            | "event"
            | "data"
            | "context"
            | "message-subject"
            | "total-bytes"
            | "responsesize"
            | "requestsize"
            | "totalrequesttime"
            | "latency"
            | "eventid"
            | "event id"
            | "이벤트 id"
            | "level"
            | "수준"
            | "source"
            | "원본"
            | "provider"
            | "providername"
            | "channel"
            | "logname"
            | "computer"
            | "machinename"
            | "작업 범주"
            | "task category"
            | "account"
            | "activity"
            | "ipaddress"
            | "commandline"
            | "payload"
            | "message"
            | "recordnumber"
            | "eventrecordid"
    )
}

fn is_exchange_csv_header(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    (low.contains("date-time")
        && (low.contains("sender-address")
            || low.contains("client-ip")
            || low.contains("recipient-address")
            || low.contains("remote-endpoint")
            || low.contains("connector-id")
            || low.contains("session-id")))
        || (low.contains("datetime")
            && (low.contains("urlstem")
                || low.contains("authenticateduser")
                || low.contains("cmdlet")
                || low.contains("anchormailbox")
                || low.contains("soapaction")
                || low.contains("clientipaddress")))
        || (low.contains("cmdletname") && low.contains("caller"))
}

fn is_windows_event_csv_header(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    let has_en_id = low.contains("eventid") || low.contains("event id");
    let has_en_meta = low.contains("timecreated")
        || low.contains("timegenerated")
        || low.contains("date and time")
        || low.contains("channel")
        || low.contains("computer")
        || low.contains("level");
    let has_ko = line.contains("이벤트 ID")
        && (line.contains("날짜 및 시간") || line.contains("수준") || line.contains("원본"));
    (has_en_id && has_en_meta) || has_ko
}

#[must_use]
pub fn is_exchange_uri(uri_or_query: &str) -> bool {
    let low = uri_or_query.to_ascii_lowercase();
    low.contains("/owa")
        || low.contains("/ecp")
        || low.contains("/ews")
        || low.contains("/autodiscover")
        || low.contains("/mapi")
        || low.contains("/rpc/rpcproxy.dll")
        || low.contains("/microsoft-server-activesync")
        || low.contains("/oab")
        || low.contains("/powershell")
}

fn split_row(line: &str, delim: u8) -> Vec<String> {
    if delim == b'\t' {
        line.split('\t').map(str::to_string).collect()
    } else {
        parse_rfc4180_csv_row(line)
    }
}

fn json_str_any(v: &Value, ptrs: &[&str]) -> Option<String> {
    for &p in ptrs {
        if let Some(val) = v.pointer(p) {
            if let Some(s) = scalar_to_string(val) {
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

fn json_u32_any(v: &Value, ptrs: &[&str]) -> Option<u32> {
    for &p in ptrs {
        if let Some(val) = v.pointer(p) {
            if let Some(n) = val.as_u64() {
                return u32::try_from(n).ok();
            }
            if let Some(s) = val.as_str() {
                if let Ok(n) = s.trim().parse::<u32>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn json_u64_any(v: &Value, ptrs: &[&str]) -> Option<u64> {
    for &p in ptrs {
        if let Some(val) = v.pointer(p) {
            if let Some(n) = val.as_u64() {
                return Some(n);
            }
            if let Some(s) = val.as_str() {
                if let Ok(n) = s.trim().parse::<u64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn scalar_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}
