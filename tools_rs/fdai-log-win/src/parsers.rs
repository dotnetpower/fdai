//! Structured streaming parsers for Windows Event XML, JSON/JSONL (Winlogbeat / EvtxECmd /
//! Chainsaw / PowerShell), IIS W3C Extended Logs, Exchange Server CSV logs (HttpProxy,
//! MessageTracking, CmdletInfra, EWS, ActiveSync, SMTP), Windows Event CSV/TSV, and plain lines.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_domain_core::subscription_security_shield::entra_signin_detector::parse_rfc4180_csv_row;
use serde_json::Value;

use crate::evtx_parser::normalize_windows_event_fields;
use crate::model::{LogDomain, OnPremEvent};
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
    pub w3c_fields: Vec<String>,
    pub csv_headers: Vec<String>,
    pub csv_delimiter: u8,
    pub is_exchange_hint: bool,
    xml_buf: String,
    in_xml_event: bool,
    xml_start_line: u64,
    pub line_no: u64,
}

impl TextStreamParser {
    #[must_use]
    pub fn new(source_file: &str, filename_hint: &str) -> Self {
        let low = filename_hint.to_ascii_lowercase();
        let is_exchange_hint = low.contains("msgtrk")
            || low.contains("messagetracking")
            || low.contains("httpproxy")
            || low.contains("cmdlet")
            || low.contains("ews")
            || low.contains("owa")
            || low.contains("ecp")
            || low.contains("exchange")
            || low.contains("smtpreceive")
            || low.contains("smtpsend");
        Self {
            format: TextLogFormat::Unknown,
            source_file: source_file.to_string(),
            filename_hint: low,
            w3c_fields: Vec::new(),
            csv_headers: Vec::new(),
            csv_delimiter: b',',
            is_exchange_hint,
            xml_buf: String::new(),
            in_xml_event: false,
            xml_start_line: 0,
            line_no: 0,
        }
    }

    /// Feed a single decoded line; returns zero or more parsed [`OnPremEvent`] records.
    pub fn feed_line(&mut self, raw_line: &str) -> Vec<OnPremEvent> {
        self.line_no = self.line_no.saturating_add(1);
        let line = raw_line.trim_start_matches('\u{feff}').trim_end_matches(['\r', '\n']);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        // Handle multi-line Windows XML `<Event ...> ... </Event>`
        if self.in_xml_event || trimmed.starts_with("<Event") || trimmed.starts_with("<Events") || trimmed.starts_with("<?xml") {
            self.format = TextLogFormat::WindowsXml;
            return self.feed_xml_line(trimmed);
        }

        // Handle W3C / Exchange `#Software:` and `#Fields:` directives
        if let Some(rest) = trimmed.strip_prefix("#Software:") {
            if rest.to_ascii_lowercase().contains("exchange") {
                self.is_exchange_hint = true;
            }
            return Vec::new();
        }
        if let Some(fields_raw) = trimmed.strip_prefix("#Fields:") {
            let body = fields_raw.trim();
            if body.contains(',') && !body.contains("cs-uri-stem") {
                self.format = TextLogFormat::ExchangeCsv;
                self.csv_headers = body.split(',').map(|s| s.trim().to_string()).collect();
                self.csv_delimiter = b',';
            } else {
                self.format = TextLogFormat::W3cIis;
                self.w3c_fields = body.split_whitespace().map(str::to_string).collect();
            }
            return Vec::new();
        }
        if trimmed.starts_with('#') {
            return Vec::new();
        }

        // Auto-detect on first non-comment data line
        if self.format == TextLogFormat::Unknown {
            if trimmed.starts_with('{') {
                self.format = TextLogFormat::JsonLines;
            } else if is_exchange_csv_header(trimmed) {
                self.format = TextLogFormat::ExchangeCsv;
                self.csv_delimiter = if trimmed.contains('\t') && !trimmed.contains(',') { b'\t' } else { b',' };
                self.csv_headers = split_row(trimmed, self.csv_delimiter);
                return Vec::new();
            } else if is_windows_event_csv_header(trimmed) {
                self.format = TextLogFormat::WindowsEventCsv;
                self.csv_delimiter = if trimmed.contains('\t') && !trimmed.contains(',') { b'\t' } else { b',' };
                self.csv_headers = split_row(trimmed, self.csv_delimiter);
                return Vec::new();
            } else {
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
            TextLogFormat::ExchangeCsv => {
                parse_exchange_csv_line(trimmed, &self.csv_headers, self.csv_delimiter, &self.source_file, self.line_no)
                    .into_iter()
                    .collect()
            }
            TextLogFormat::WindowsEventCsv => {
                parse_windows_csv_line(trimmed, &self.csv_headers, self.csv_delimiter, &self.source_file, self.line_no)
                    .into_iter()
                    .collect()
            }
            TextLogFormat::WindowsXml => self.feed_xml_line(trimmed),
            TextLogFormat::PlainText | TextLogFormat::Unknown => {
                parse_plain_line(trimmed, self.is_exchange_hint, &self.source_file, self.line_no)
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
    let mut ev = OnPremEvent {
        source_file: source_file.to_string(),
        source_pointer: format!("L{line_no}"),
        ..OnPremEvent::default()
    };

    // Timestamp extraction across Winlogbeat, Event Viewer JSON, EvtxECmd, Exchange JSON
    let ts_str = json_str_any(
        v,
        &[
            "/Event/System/TimeCreated/@SystemTime",
            "/Event/System/TimeCreated/SystemTime",
            "/@timestamp",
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
            "/Provider",
            "/ProviderName",
        ],
    )
    .unwrap_or_default();
    ev.computer = json_str_any(
        v,
        &[
            "/Event/System/Computer",
            "/winlog/computer_name",
            "/host/name",
            "/Computer",
            "/MachineName",
            "/computer",
        ],
    )
    .unwrap_or_default();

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
    normalize_windows_event_fields(&mut ev);
    Some(ev)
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
    for (i, f) in fields.iter().enumerate() {
        if let Some(&val) = cols.get(i) {
            if val != "-" && !val.is_empty() {
                map.insert(f.to_ascii_lowercase(), val.to_string());
            }
        }
    }
    let date_s = map.get("date").map(String::as_str).unwrap_or("");
    let time_s = map.get("time").map(String::as_str).unwrap_or("");
    let ts_ms = parse_w3c_date_time_ms(date_s, time_s)
        .or_else(|| map.get("date-time").and_then(|s| parse_flexible_timestamp_ms(s)))
        .unwrap_or(0);

    let uri = map.get("cs-uri-stem").cloned().unwrap_or_default();
    let query = map.get("cs-uri-query").cloned().unwrap_or_default();
    let method = map.get("cs-method").cloned().unwrap_or_default();
    let status = map.get("sc-status").and_then(|s| s.parse::<u16>().ok());
    let source_ip = map
        .get("c-ip")
        .or_else(|| map.get("x-forwarded-for"))
        .cloned()
        .unwrap_or_default();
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
        http_method: method,
        http_uri: uri.clone(),
        http_query: query,
        http_status: status,
        user_agent,
        target_object: uri,
        fields: map,
        raw_excerpt: truncate_str(line, 1200),
        source_file: source_file.to_string(),
        source_pointer: format!("L{line_no}"),
        ..OnPremEvent::default()
    })
}

/// Parse one Exchange Server CSV log line (`HttpProxy`, `MessageTracking`, `CmdletInfra`, `EWS`, `SMTP`).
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

    let ts_raw = get_any(&["datetime", "date-time", "timestamp", "time", "start-time"]);
    let ts_ms = parse_flexible_timestamp_ms(&ts_raw)
        .or_else(|| extract_fast_timestamp_ms(line))
        .unwrap_or(0);

    let computer = get_any(&["server-hostname", "serverhostname", "servername", "server-ip", "machinename"]);
    let actor = get_any(&[
        "authenticateduser",
        "anchorMailbox",
        "anchormailbox",
        "sender-address",
        "user",
        "username",
        "caller",
        "mailbox",
    ]);
    let target_user = get_any(&["recipient-address", "targetmailbox", "target"]);
    let source_ip = get_any(&[
        "clientipaddress",
        "client-ip",
        "remote-endpoint",
        "original-client-ip",
        "c-ip",
    ])
    .split(':')
    .next()
    .unwrap_or("")
    .to_string();
    let http_uri = get_any(&["urlstem", "cs-uri-stem", "uri", "requestpath"]);
    let http_query = get_any(&["urlquery", "cs-uri-query", "query"]);
    let http_method = get_any(&["httpmethod", "cs-method", "method", "action"]);
    let http_status = get_any(&["httpstatus", "sc-status", "statuscode"])
        .parse::<u16>()
        .ok();
    let user_agent = get_any(&["useragent", "cs(user-agent)", "clientinfo"]);
    let cmdlet = get_any(&["cmdlet", "command", "parameters", "event-id", "message-subject"]);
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
        http_method,
        http_uri,
        http_query,
        http_status,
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

    let ts_raw = get_ci(&["TimeCreated", "Date and Time", "Timestamp", "UtcTime", "TimeGenerated"]);
    let ts_ms = parse_flexible_timestamp_ms(&ts_raw)
        .or_else(|| extract_fast_timestamp_ms(line))
        .unwrap_or(0);
    let event_id = get_ci(&["EventId", "EventID", "Event ID", "Id"]).parse::<u32>().ok();
    let record_id = get_ci(&["RecordNumber", "EventRecordId", "RecordId"]).parse::<u64>().ok();
    let channel = get_ci(&["Channel", "LogName", "Log"]);
    let provider = get_ci(&["Provider", "ProviderName", "Source"]);
    let computer = get_ci(&["Computer", "MachineName", "Host"]);

    // EvtxECmd often embeds JSON in `Payload` column; unpack its EventData keys if present.
    let payload_str = get_ci(&["Payload", "PayloadData1", "Message"]);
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

fn parse_plain_line(
    line: &str,
    is_exchange_hint: bool,
    source_file: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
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

fn is_exchange_csv_header(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    (low.contains("date-time") && (low.contains("sender-address") || low.contains("client-ip") || low.contains("recipient-address")))
        || (low.contains("datetime") && (low.contains("urlstem") || low.contains("authenticateduser") || low.contains("cmdlet") || low.contains("anchormailbox")))
}

fn is_windows_event_csv_header(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    (low.contains("eventid") || low.contains("event id"))
        && (low.contains("timecreated") || low.contains("date and time") || low.contains("channel") || low.contains("computer") || low.contains("level"))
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
