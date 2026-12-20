//! Enterprise AD, Pre-Ransomware Kill-Chain, Deduplication, Stratified Reservoir,
//! Role-Aware Guidance, Sample Evidence, Dual PowerShell Triage & 100% Catalog Regression Tests.
//!
//! All hostnames, domains, IPs (RFC 5737 / RFC 1918), and accounts are 100% synthetic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fdai_contracts::xlsx_workbook::WorkbookLocale;
use fdai_log_win::detectors::{run_onprem_analysis, AnalyzeOptions, OnPremStreamingEngine};
use fdai_log_win::html_report::{render_onprem_html_report, HtmlReportOptions};
use fdai_log_win::model::{BreachVerdict, LogDomain, MaskScope, OnPremEvent, Severity};
use fdai_log_win::rules_catalog::lookup_rule_display;
use fdai_log_win::run_cli;
use fdai_log_win::xlsx_report::{build_onprem_xlsx_spec, XlsxReportOptions};

fn make_temp_dir(tag: &str) -> Result<PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "fdai_log_win_{tag}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).map_err(|e| format!("failed to create temp dir: {e}"))?;
    Ok(dir)
}

#[test]
fn cli_requires_coverage_for_each_host_and_channel_in_the_window() -> Result<(), String> {
    let dir = make_temp_dir("required-channel")?;
    let input = dir.join("bundle.xml");
    let output = dir.join("report.json");
    let event = |host, time| format!(
        r#"<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><TimeCreated SystemTime="{time}"/><Channel>Security</Channel><Computer>{host}</Computer></System><EventData><Data Name="NewProcessName">C:\Windows\System32\notepad.exe</Data></EventData></Event>"#
    );
    for (dc_time, missing) in [("2026-12-16T03:01:00Z", false), ("2026-12-15T03:01:00Z", true)] {
        fs::write(&input, format!("<Events>\n{}\n{}\n</Events>",
            event("MEMBER01.example.test", "2026-12-16T03:00:00Z"),
            event("DC01.example.test", dc_time),
        )).map_err(|e| e.to_string())?;
        run_cli(&[
            "analyze".into(), input.display().to_string(),
            "--date".into(), "2026-12-16".into(),
            "--require-channel".into(), "member01.example.test=Security".into(),
            "--require-channel".into(), "dc01.example.test=Security".into(),
            "--report-json".into(), output.display().to_string(), "--quiet".into(),
        ])?;
        let report: fdai_log_win::model::OnPremAnalysisReport =
            serde_json::from_slice(&fs::read(&output).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let expected = if missing { BreachVerdict::InsufficientEvidence } else { BreachVerdict::NoMajorIndicators };
        assert_eq!(report.verdict, expected);
        let gaps: Vec<_> = report.evidence_integrity.issues.iter()
            .filter(|issue| issue.issue_id == "INT-REQUIRED-CHANNEL").collect();
        if missing {
            assert_eq!(gaps.len(), 1);
            assert_eq!(gaps[0].host, "dc01.example.test");
            assert_eq!(gaps[0].channel, "security");
        } else {
            assert!(gaps.is_empty());
        }
    }
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(())
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let off = out.len() as u32;
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let crc_val = crc.sum();
        let sz = data.len() as u32;
        let nb = name.as_bytes();
        // Local file header
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // method = store
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc_val.to_le_bytes());
        out.extend_from_slice(&sz.to_le_bytes());
        out.extend_from_slice(&sz.to_le_bytes());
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
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc_val.to_le_bytes());
        cd.extend_from_slice(&sz.to_le_bytes());
        cd.extend_from_slice(&sz.to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_sz = cd.len() as u32;
    out.extend_from_slice(&cd);
    // EOCD
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_sz.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn p0_dedup_write_mask_token_boundary_and_stratified_cap_regression() -> Result<(), String> {
    let dir = make_temp_dir("p0_enterprise_ad")?;

    // 1. P0 #1: Sibling extracted log + `.zip` containing identical bytes + copied duplicate MUST deduplicate (no 2x counting)
    let ev_xml = r#"<Events>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4624</EventID><EventRecordID>1001</EventRecordID><TimeCreated SystemTime="2026-12-16T01:00:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="TargetUserName">syn_user01</Data><Data Name="LogonType">3</Data><Data Name="IpAddress">10.99.0.21</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4624</EventID><EventRecordID>1002</EventRecordID><TimeCreated SystemTime="2026-12-16T01:01:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="TargetUserName">syn_user02</Data><Data Name="LogonType">3</Data><Data Name="IpAddress">10.99.0.22</Data></EventData></Event>
</Events>"#;
    let evtx_bytes = ev_xml.as_bytes();
    fs::write(dir.join("SYN-DC01-Security.xml"), evtx_bytes).map_err(|e| e.to_string())?;
    let zip_bytes = build_stored_zip(&[("SYN-DC01-Security.xml", evtx_bytes)]);
    fs::write(dir.join("SYN-DC01-Security.xml.zip"), &zip_bytes).map_err(|e| e.to_string())?;
    // Also place an exact copy under another filename to verify plain SHA-256 dedup
    fs::write(dir.join("SYN-DC01-Security-copy.xml"), evtx_bytes).map_err(|e| e.to_string())?;
    // And an overlapping rolling file with EventRecordID 1002 repeated + 1003 new to verify record-level dedup
    let overlap_xml = r#"<Events>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4624</EventID><EventRecordID>1002</EventRecordID><TimeCreated SystemTime="2026-12-16T01:01:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="TargetUserName">syn_user02</Data><Data Name="LogonType">3</Data><Data Name="IpAddress">10.99.0.22</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4624</EventID><EventRecordID>1003</EventRecordID><TimeCreated SystemTime="2026-12-16T01:02:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="TargetUserName">syn_user03</Data><Data Name="LogonType">3</Data><Data Name="IpAddress">10.99.0.23</Data></EventData></Event>
</Events>"#;
    fs::write(dir.join("SYN-DC01-Security-rollover.xml"), overlap_xml).map_err(|e| e.to_string())?;

    let dedup_report = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![dir.clone()],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    assert_eq!(
        dedup_report.in_window_events, 3,
        "identical sibling file + .zip + copy + overlapping record must yield 3 unique events"
    );
    assert!(
        dedup_report.duplicate_files_skipped >= 2,
        "expected >=2 deduplicated files/archive members, got {}",
        dedup_report.duplicate_files_skipped
    );
    assert!(
        dedup_report.duplicate_events_skipped >= 1,
        "expected >=1 overlapping EventRecordID deduplicated, got {}",
        dedup_report.duplicate_events_skipped
    );

    // 2. P0 #2, #3, #4: Benign GPO ReadData + Benign 0x20080 ReadAttributes + Benign non-exec substring `htran`/`frpc`
    let benign_dir = dir.join("benign_5145");
    fs::create_dir_all(&benign_dir).map_err(|e| e.to_string())?;
    let mut benign_xml = String::from("<Events>\n");
    for i in 0..55 {
        benign_xml.push_str(&format!(
            r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>5145</EventID><EventRecordID>{}</EventRecordID><TimeCreated SystemTime="2026-12-16T02:00:{:02}.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">SYN-WS01$</Data><Data Name="ShareName">\\*\SYSVOL</Data><Data Name="RelativeTargetName">lab.example\Policies\{{31B2F340}}\Machine\Preferences\ScheduledTasks\ScheduledTasks.xml</Data><Data Name="AccessMask">0x20080</Data><Data Name="AccessList">%%1538 %%4423</Data><Data Name="IpAddress">10.99.1.50</Data></EventData></Event>
"#,
            2000 + i,
            i % 60
        ));
    }
    // Non-execution Security event with accidental substring `htran` / `frpc` inside usernames/notes
    benign_xml.push_str(
        r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4624</EventID><EventRecordID>2999</EventRecordID><TimeCreated SystemTime="2026-12-16T02:05:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="TargetUserName">myhtran_svc</Data><Data Name="WorkstationName">DEPT-FRPC01</Data><Data Name="LogonType">3</Data><Data Name="IpAddress">10.99.1.55</Data></EventData></Event>
</Events>"#,
    );
    fs::write(benign_dir.join("benign_gpo_reads.xml"), &benign_xml).map_err(|e| e.to_string())?;
    let benign_rep = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![benign_dir],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    assert!(
        !benign_rep.findings.iter().any(|f| matches!(
            f.rule_id.as_str(),
            "AD-GPO-TASK-DEPLOY-036"
                | "INFRA-SMB-RANSOM-SPIKE-004"
                | "NET-TUNNEL-EXFIL-EXT-001"
        )),
        "benign GPO reads (0x20080) & non-exec substrings must produce 0 FP; got: {:?}",
        benign_rep
            .findings
            .iter()
            .map(|f| (&f.rule_id, &f.event_or_status))
            .collect::<Vec<_>>()
    );

    // 3. GPO access signal, observed file activity, and token-bounded process execution.
    let attack_dir = dir.join("attack_p0");
    fs::create_dir_all(&attack_dir).map_err(|e| e.to_string())?;
    let mut attack_xml = String::from("<Events>\n");
    attack_xml.push_str(
        r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>5145</EventID><EventRecordID>3001</EventRecordID><TimeCreated SystemTime="2026-12-16T03:00:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">syn_rogue_admin</Data><Data Name="ShareName">\\*\SYSVOL</Data><Data Name="RelativeTargetName">lab.example\Policies\{31B2F340}\Machine\Preferences\ScheduledTasks\ScheduledTasks.xml</Data><Data Name="AccessMask">0x10002</Data><Data Name="AccessList">%%4417 %%1537</Data><Data Name="IpAddress">10.99.2.99</Data></EventData></Event>
"#,
    );
    for i in 0..45 {
        attack_xml.push_str(&format!(
            r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4663</EventID><EventRecordID>{}</EventRecordID><TimeCreated SystemTime="2026-12-16T03:01:{:02}.000Z"/><Channel>Security</Channel><Computer>SYN-FS01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">syn_writer</Data><Data Name="ObjectType">File</Data><Data Name="ObjectName">C:\Lab\doc_{i}.xlsx</Data><Data Name="AccessMask">0x10002</Data></EventData></Event>
"#,
            3100 + i,
            i % 60
        ));
    }
    attack_xml.push_str(
        r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><EventRecordID>3999</EventRecordID><TimeCreated SystemTime="2026-12-16T03:02:00.000Z"/><Channel>Security</Channel><Computer>SYN-FS01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">syn_rogue_admin</Data><Data Name="NewProcessName">C:\Users\Public\frpc.exe</Data><Data Name="CommandLine">C:\Users\Public\frpc.exe -c C:\Users\Public\tunnel.ini</Data></EventData></Event>
</Events>"#,
    );
    fs::write(attack_dir.join("attack_p0.xml"), &attack_xml).map_err(|e| e.to_string())?;
    let attack_rep = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![attack_dir],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    let rules: BTreeSet<&str> = attack_rep.findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(rules.contains("AD-GPO-TASK-DEPLOY-036"), "verified write 5145 must trigger GPO deploy");
    assert!(rules.contains("INFRA-SMB-RANSOM-SPIKE-004"), "distinct audited file writes must trigger a file activity signal");
    assert!(rules.contains("NET-TUNNEL-EXFIL-EXT-001"), "token-bounded frpc.exe 4688 must trigger tunnel rule");

    // Verify INFRA-SMB-RANSOM-SPIKE-004 is NOT misattributed to VirtualizationBackup and no 0-file pillar says partial
    for f in attack_rep
        .findings
        .iter()
        .filter(|f| f.rule_id == "INFRA-SMB-RANSOM-SPIKE-004")
    {
        assert_ne!(
            f.domain,
            LogDomain::VirtualizationBackup,
            "Windows Security 4663 file activity must not be attributed to VirtualizationBackup"
        );
    }

    fn file_burst_requires_audited_operations_on_distinct_targets_in_event_time() {
        const RULE: &str = "INFRA-SMB-RANSOM-SPIKE-004";
        let run = |event_id, spacing, same_file, reverse, mask: &str| {
            let mut engine = OnPremStreamingEngine::new(None, None, 100);
            let sequence: Vec<i64> = if reverse { (0..40).rev().collect() } else { (0..40).collect() };
            for i in sequence {
                let file = if same_file { 0 } else { i };
                let event = OnPremEvent {
                    computer: "FILE01.example.test".into(),
                    channel: "Security".into(),
                    provider: "Microsoft-Windows-Security-Auditing".into(),
                    actor: "lab-writer".into(),
                    domain: Some(LogDomain::WindowsEvent),
                    event_id: Some(event_id),
                    timestamp_ms: 1_700_000_000_000 + i * spacing,
                    fields: [
                        ("ObjectType".into(), "File".into()),
                        ("ObjectName".into(), format!("C:\\Lab\\document-{file}.encrypted")),
                        ("RelativeTargetName".into(), format!("document-{file}.encrypted")),
                        ("AccessMask".into(), mask.into()),
                        ("AccessReason".into(), "Denied by share access policy".into()),
                    ].into(),
                    ..OnPremEvent::default()
                };
                engine.ingest_event(&event);
            }
            engine.finalize(0)
        };
        for report in [
            run(5145, 1_000, false, false, "0x2"),
            run(4663, 1_000, true, false, "0x2"),
            run(4663, 1_000, false, false, "0x20080"),
            run(4663, 180_000, false, true, "0x2"),
        ] {
            assert!(!report.findings.iter().any(|f| f.rule_id == RULE));
        }
        for reverse in [false, true] {
            let report = run(4663, 1_000, false, reverse, "0x2");
            assert_eq!(report.findings.iter().filter(|f| f.rule_id == RULE).count(), 1);
            assert_ne!(report.verdict, BreachVerdict::LikelyCompromised);
            assert_eq!(report.ontology_inference.confirmed_intrusion_episodes, 0);
        }
        for (event_id, total, one_process, expected) in [
            (11, 40, true, false), (11, 100, true, true),
            (23, 40, false, false), (26, 40, true, true),
        ] {
            let mut engine = OnPremStreamingEngine::new(None, None, 100);
            for i in 0..total {
                let process_id = if one_process { 1 } else { i + 1 };
                engine.ingest_event(&OnPremEvent {
                    computer: "FILE01.example.test".into(),
                    channel: "Microsoft-Windows-Sysmon/Operational".into(),
                    provider: "Microsoft-Windows-Sysmon".into(),
                    domain: Some(LogDomain::WindowsEvent),
                    event_id: Some(event_id),
                    timestamp_ms: 1_700_000_000_000 + i * 500,
                    fields: [
                        ("ProcessGuid".into(), format!("{{00000000-0000-0000-0000-{process_id:012}}}")),
                        ("TargetFilename".into(), format!("C:\\Lab\\document-{i}.txt")),
                    ].into(),
                    ..OnPremEvent::default()
                });
            }
            let report = engine.finalize(0);
            assert_eq!(report.findings.iter().any(|f| f.rule_id == RULE), expected);
            assert_eq!(report.ontology_inference.confirmed_intrusion_episodes, 0);
        }
    }

    fn collection_failure_and_empty_window_cannot_look_clear() -> Result<(), String> {
        let dir = make_temp_dir("collection-evidence")?;
        let input = dir.join("Security.xml");
        fs::write(
            &input,
            r#"<Event><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><EventRecordID>1</EventRecordID><TimeCreated SystemTime="2026-12-16T03:00:00.000Z"/><Channel>Security</Channel><Computer>FILE01.example.test</Computer></System><EventData><Data Name="NewProcessName">C:\Windows\System32\notepad.exe</Data></EventData></Event>"#,
        ).map_err(|e| e.to_string())?;
        let options = AnalyzeOptions {
            inputs: vec![dir.clone()],
            quiet: true,
            ..AnalyzeOptions::default()
        };
        for status in ["ok", "failed"] {
            let manifest = format!(
                "\u{feff}{{\"host\":\"FILE01.example.test\",\"results\":[{{\"target\":\"Sysmon\",\"status\":\"{status}\"}}]}}"
            );
            fs::write(dir.join("collection-manifest.json"), manifest)
                .map_err(|e| e.to_string())?;
            let report = run_onprem_analysis(&options)?;
            assert_eq!(report.in_window_events, 1, "metadata must not be counted as an event");
            if status == "failed" {
                assert_eq!(report.verdict, BreachVerdict::InsufficientEvidence);
                assert!(report.evidence_integrity.issues.iter().any(|issue| {
                    issue.issue_id == "INT-COLLECTION" && issue.host == "FILE01.example.test" && issue.channel == "Sysmon"
                }));
            } else {
                assert_eq!(report.verdict, BreachVerdict::NoMajorIndicators);
            }
        }
        let empty = run_onprem_analysis(&AnalyzeOptions {
            inputs: vec![input],
            from_ms: Some(1_900_000_000_000),
            ..options
        })?;
        assert_eq!(empty.verdict, BreachVerdict::InsufficientEvidence);
        assert!(empty.evidence_integrity.issues.iter().any(|issue| issue.issue_id == "INT-NO-EVENTS"));
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(())
    }
    file_burst_requires_audited_operations_on_distinct_targets_in_event_time();
    collection_failure_and_empty_window_cannot_look_clear()?;
    for pillar in &attack_rep.ontology_inference.telemetry_pillars {
        assert!(
            !(pillar.observed_files == 0 && pillar.status == "partial"),
            "0-file pillar `{}` must NEVER report status `partial`",
            pillar.pillar_key
        );
    }

    // 4. P0 #5: Stratified Reservoir guarantees rare Critical rules survive even after noisy rule floods max_findings
    let mut engine = OnPremStreamingEngine::new(None, None, 100);
    for i in 0..220u64 {
        let mut ev = OnPremEvent {
            timestamp_ms: 1_765_900_000_000 + (i as i64) * 1000,
            domain: Some(LogDomain::ActiveDirectory),
            channel: String::from("Security"),
            computer: String::from("SYN-DC01"),
            event_id: Some(4740),
            record_id: Some(50_000 + i),
            target_user: format!("syn_locked_{i}"),
            source_ip: format!("198.51.100.{}", (i % 200) + 1),
            ..OnPremEvent::default()
        };
        ev.fields
            .insert(String::from("CallerComputerName"), format!("SYN-WS{i}"));
        engine.ingest_event(&ev);
    }
    // Now inject 2 rare Critical events AFTER the 100-item reservoir is already full of Medium AD-SPRAY-006
    let mut zlogon = OnPremEvent {
        timestamp_ms: 1_765_900_500_000,
        domain: Some(LogDomain::ActiveDirectory),
        channel: String::from("Security"),
        computer: String::from("SYN-DC01"),
        event_id: Some(4742),
        record_id: Some(60_001),
        actor: String::from("ANONYMOUS LOGON"),
        target_user: String::from("SYN-DC01$"),
        raw_excerpt: String::from("SubjectUserName=ANONYMOUS LOGON TargetUserName=SYN-DC01$"),
        ..OnPremEvent::default()
    };
    zlogon.fields.insert(String::from("SubjectUserName"), String::from("ANONYMOUS LOGON"));
    engine.ingest_event(&zlogon);

    let mut priv_grp = OnPremEvent {
        timestamp_ms: 1_765_900_505_000,
        domain: Some(LogDomain::ActiveDirectory),
        channel: String::from("Security"),
        computer: String::from("SYN-DC01"),
        event_id: Some(4728),
        record_id: Some(60_002),
        actor: String::from("syn_rogue"),
        target_user: String::from("syn_backdoor_da"),
        target_object: String::from("Domain Admins"),
        raw_excerpt: String::from("TargetUserName=Domain Admins MemberName=CN=syn_backdoor_da"),
        ..OnPremEvent::default()
    };
    priv_grp.fields.insert(String::from("TargetUserName"), String::from("Domain Admins"));
    priv_grp.fields.insert(String::from("MemberName"), String::from("CN=syn_backdoor_da"));
    engine.ingest_event(&priv_grp);

    let capped_rep = engine.finalize(10);
    assert!(capped_rep.total_findings >= 222, "exact total count must remain uncompressed");
    let preserved: BTreeSet<&str> = capped_rep.findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(preserved.contains("AD-ZEROLOGON-032"), "rare Critical Zerologon must survive stratified reservoir");
    assert!(preserved.contains("AD-PRIV-ESC-007"), "rare Critical Priv Group Escalation must survive stratified reservoir");

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn p1_enterprise_ad_dcsync_spray_backup_zerologon_and_profile_regression() -> Result<(), String> {
    let dir = make_temp_dir("p1_enterprise_ad")?;

    let xml = r#"<Events>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4662</EventID><EventRecordID>101</EventRecordID><TimeCreated SystemTime="2026-12-16T04:00:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">syn_dirsync</Data><Data Name="ObjectServer">DS</Data><Data Name="Properties">{1131f6aa-9c07-11d1-f79f-00c04fc2dcd2}</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4662</EventID><EventRecordID>102</EventRecordID><TimeCreated SystemTime="2026-12-16T04:00:05.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">syn_attacker</Data><Data Name="ObjectServer">DS</Data><Data Name="Properties">{1131f6ad-9c07-11d1-f79f-00c04fc2dcd2}</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4663</EventID><EventRecordID>103</EventRecordID><TimeCreated SystemTime="2026-12-16T04:01:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">SYN-DC01$</Data><Data Name="ProcessName">C:\Windows\System32\wbengine.exe</Data><Data Name="ObjectName">\Device\HarddiskVolumeShadowCopy1\Windows\NTDS\ntds.dit</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4663</EventID><EventRecordID>104</EventRecordID><TimeCreated SystemTime="2026-12-16T04:02:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">syn_attacker</Data><Data Name="ProcessName">C:\Windows\System32\ntdsutil.exe</Data><Data Name="ObjectName">\Device\HarddiskVolumeShadowCopy2\Windows\NTDS\ntds.dit</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="NETLOGON"/><EventID>5829</EventID><EventRecordID>105</EventRecordID><TimeCreated SystemTime="2026-12-16T04:03:00.000Z"/><Channel>System</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="TargetUserName">SYN-NAS01$</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4742</EventID><EventRecordID>106</EventRecordID><TimeCreated SystemTime="2026-12-16T04:04:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">ANONYMOUS LOGON</Data><Data Name="TargetUserName">SYN-DC01$</Data></EventData></Event>
</Events>"#;
    let xml_path = dir.join("p1_ad.xml");
    fs::write(&xml_path, xml).map_err(|e| e.to_string())?;

    // Also add 20 placeholder/expired 4625 events that MUST NOT trigger AD-SPRAY-006
    let mut spray_noise = String::from("<Events>\n");
    for i in 0..20 {
        spray_noise.push_str(&format!(
            r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4625</EventID><EventRecordID>{}</EventRecordID><TimeCreated SystemTime="2026-12-16T04:10:{:02}.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="TargetUserName">syn_expired_{i}</Data><Data Name="IpAddress">{}</Data><Data Name="SubStatus">{}</Data></EventData></Event>
"#,
            200 + i,
            i,
            if i < 10 { "WORKSTATION" } else { "10.99.5.10" },
            if i < 10 { "0xC000006A" } else { "0xC0000071" },
        ));
    }
    spray_noise.push_str("</Events>");
    fs::write(dir.join("spray_noise.xml"), &spray_noise).map_err(|e| e.to_string())?;

    let rep = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![dir.clone()],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    // P1 #6: DCSync GUID severity split
    let dcsync_aa = rep
        .findings
        .iter()
        .find(|f| f.rule_id == "AD-DCSYNC-001" && f.actor.eq_ignore_ascii_case("syn_dirsync"))
        .ok_or("1131f6aa must fire AD-DCSYNC-001")?;
    assert_eq!(dcsync_aa.severity, Severity::High, "1131f6aa only must be HIGH, not Critical");
    assert!(dcsync_aa.event_or_status.contains("1131f6aa"));

    let dcsync_ad = rep
        .findings
        .iter()
        .find(|f| f.rule_id == "AD-DCSYNC-001" && f.actor.eq_ignore_ascii_case("syn_attacker"))
        .ok_or("1131f6ad must fire AD-DCSYNC-001")?;
    assert_eq!(dcsync_ad.severity, Severity::Critical, "1131f6ad hash replication must be CRITICAL");
    assert!(dcsync_ad.event_or_status.contains("1131f6ad"));

    // P1 #7: No false spray on WORKSTATION placeholder or 0xC0000071 expired password
    assert!(
        !rep.findings.iter().any(|f| f.rule_id == "AD-SPRAY-006"),
        "placeholder IP and expired-password 0xC0000071 must NOT fire AD-SPRAY-006"
    );

    // P1 #8: Benign DC$ wbengine.exe backup suppressed; ntdsutil.exe fires AD-SHADOWCOPY-019 ONCE (no SIGMA-AD-NTDS-004 dup)
    assert!(
        !rep.findings
            .iter()
            .any(|f| f.actor.eq_ignore_ascii_case("SYN-DC01$")
                && matches!(f.rule_id.as_str(), "AD-SHADOWCOPY-019" | "SIGMA-AD-NTDS-004")),
        "benign DC$ wbengine.exe NTDS backup must produce 0 shadowcopy/NTDS findings"
    );
    assert!(
        rep.findings
            .iter()
            .any(|f| f.rule_id == "AD-SHADOWCOPY-019" && f.actor.eq_ignore_ascii_case("syn_attacker")),
        "ntdsutil.exe by syn_attacker must trigger AD-SHADOWCOPY-019"
    );
    assert!(
        !rep.findings.iter().any(|f| f.rule_id == "SIGMA-AD-NTDS-004"),
        "duplicate SIGMA-AD-NTDS-004 must be deduplicated when AD-SHADOWCOPY-019 fired"
    );

    // P1 #9: 5829 separated from 4742 Anonymous Zerologon
    let legacy_5829 = rep
        .findings
        .iter()
        .find(|f| f.rule_id == "AD-NETLOGON-LEGACY-5829")
        .ok_or("Event 5829 must emit AD-NETLOGON-LEGACY-5829")?;
    assert_eq!(legacy_5829.severity, Severity::High);
    let confirmed_zlogon = rep
        .findings
        .iter()
        .find(|f| f.rule_id == "AD-ZEROLOGON-032")
        .ok_or("4742 Anonymous on DC$ must emit AD-ZEROLOGON-032")?;
    assert_eq!(confirmed_zlogon.severity, Severity::Critical);

    // P2 #12: Enterprise `--profile` suppresses authorized `sync_account` 1131f6aa (HIGH) while NEVER suppressing 1131f6ad (CRITICAL)
    let profile_path = dir.join("enterprise_profile.json");
    fs::write(
        &profile_path,
        r#"{"dc_hosts":["SYN-DC01"],"sync_accounts":["syn_dirsync"],"relay_hosts":["10.99.5.10"]}"#,
    )
    .map_err(|e| e.to_string())?;
    let profiled_rep = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![xml_path],
        profile_file: Some(profile_path),
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    assert!(
        !profiled_rep
            .findings
            .iter()
            .any(|f| f.rule_id == "AD-DCSYNC-001" && f.actor.eq_ignore_ascii_case("syn_dirsync")),
        "registered sync_account must suppress 1131f6aa HIGH alert"
    );
    assert!(
        profiled_rep
            .findings
            .iter()
            .any(|f| f.rule_id == "AD-DCSYNC-001" && f.actor.eq_ignore_ascii_case("syn_attacker")),
        "CRITICAL 1131f6ad hash replication must NEVER be suppressed by profile"
    );

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn p2_pre_ransomware_killchain_sample_evidence_ps_triage_round2_and_catalog_100pct() -> Result<(), String> {
    let dir = make_temp_dir("p2_pre_ransomware")?;

    // Build a multi-stage Pre-Ransomware Kill-Chain synthetic corpus
    let pre_ransom_xml = r#"<Events>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Windows Defender"/><EventID>5001</EventID><EventRecordID>401</EventRecordID><TimeCreated SystemTime="2026-12-16T05:00:00.000Z"/><Channel>Microsoft-Windows-Windows Defender/Operational</Channel><Computer>SYN-FS01.lab.example</Computer></System><EventData><Data Name="Product Name">Microsoft Defender Antivirus</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Service Control Manager"/><EventID>7040</EventID><EventRecordID>402</EventRecordID><TimeCreated SystemTime="2026-12-16T05:01:00.000Z"/><Channel>System</Channel><Computer>SYN-FS01.lab.example</Computer></System><EventData><Data Name="param1">Veeam Backup Service</Data><Data Name="param2">auto start</Data><Data Name="param3">disabled</Data><Data Name="param4">VeeamBackupSvc</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Service Control Manager"/><EventID>7045</EventID><EventRecordID>403</EventRecordID><TimeCreated SystemTime="2026-12-16T05:02:00.000Z"/><Channel>System</Channel><Computer>SYN-FS01.lab.example</Computer></System><EventData><Data Name="ServiceName">AnyDesk</Data><Data Name="ImagePath">C:\ProgramData\AnyDesk\AnyDesk.exe --service</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>4688</EventID><EventRecordID>404</EventRecordID><TimeCreated SystemTime="2026-12-16T05:03:00.000Z"/><Channel>Security</Channel><Computer>SYN-FS01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">syn_operator</Data><Data Name="NewProcessName">C:\Windows\System32\bcdedit.exe</Data><Data Name="CommandLine">bcdedit.exe /set {default} safeboot network</Data></EventData></Event>
<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event"><System><Provider Name="Microsoft-Windows-Security-Auditing"/><EventID>5145</EventID><EventRecordID>405</EventRecordID><TimeCreated SystemTime="2026-12-16T05:04:00.000Z"/><Channel>Security</Channel><Computer>SYN-DC01.lab.example</Computer></System><EventData><Data Name="SubjectUserName">syn_operator</Data><Data Name="ShareName">\\*\SYSVOL</Data><Data Name="RelativeTargetName">lab.example\scripts\deploy_stage.exe</Data><Data Name="AccessMask">0x10002</Data><Data Name="AccessList">%%4417</Data><Data Name="IpAddress">10.99.9.77</Data></EventData></Event>
</Events>"#;
    let xml_path = dir.join("pre_ransomware.xml");
    fs::write(&xml_path, pre_ransom_xml).map_err(|e| e.to_string())?;

    let rep = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![xml_path.clone()],
        quiet: true,
        ..AnalyzeOptions::default()
    })?;

    let hit_rules: BTreeSet<&str> = rep.findings.iter().map(|f| f.rule_id.as_str()).collect();
    for expected in [
        "RANSOM-PRE-DEFENDER-TAMPER-001",
        "RANSOM-PRE-BACKUP-STOP-002",
        "RANSOM-PRE-RMM-ABUSE-003",
        "RANSOM-PRE-SAFEBOOT-004",
        "RANSOM-PRE-SYSVOL-STAGE-005",
    ] {
        assert!(
            hit_rules.contains(expected),
            "expected pre-ransomware rule `{expected}` to fire; got: {hit_rules:?}"
        );
    }

    // Verify ONTO-FN-010 (CHAIN-010) Pre-Ransomware Kill-Chain Early Warning & missing-channel request
    assert!(
        rep.ontology_inference
            .cross_layer_inferences
            .iter()
            .any(|c| c.inference_id == "CHAIN-010" && c.severity == Severity::High && c.confidence == "LOW"),
        "expected ONTO-FN-010 (CHAIN-010) pre-ransomware early warning"
    );
    assert!(
        rep.ontology_inference.pre_ransomware_stages.len() >= 3,
        "expected >=3 pre-ransomware stages observed"
    );
    assert!(
        rep.missing_log_requests
            .iter()
            .any(|m| m.gap_id == "GAP-REQ-RANSOMWARE-PRECURSOR"),
        "expected GAP-REQ-RANSOMWARE-PRECURSOR missing log request"
    );

    // P2 #10: Verify Sample Evidence in RuleHitSummary, OntologyEpisode, HTML, and Excel
    assert!(
        rep.rule_summaries
            .iter()
            .all(|rs| !rs.sample_evidence.is_empty()),
        "every RuleHitSummary must carry representative raw sample evidence"
    );
    let html_ko = render_onprem_html_report(
        &rep,
        &HtmlReportOptions {
            locale: WorkbookLocale::Ko,
            mask_scope: MaskScope::None,
            scope_label: Some(String::from("Synthetic Pre-Ransomware Drill")),
        },
    );
    assert!(
        html_ko.contains("대표 원본 증거 발췌"),
        "HTML report must render Sample Evidence details box"
    );
    assert!(
        html_ko.contains("랜섬웨어 전조 6단계 조기경보"),
        "HTML report must render Pre-Ransomware 6-stage tracker & PowerShell toolkit"
    );
    let wb = build_onprem_xlsx_spec(
        &rep,
        &XlsxReportOptions {
            locale: WorkbookLocale::Ko,
            mask_scope: MaskScope::None,
            scope_label: None,
            ..XlsxReportOptions::default()
        },
    )?;
    let guide_sheet = wb
        .sheets
        .iter()
        .find(|s| s.id == "findings_guide")
        .ok_or("01_탐지해설 sheet must exist")?;
    assert!(
        guide_sheet
            .columns
            .iter()
            .any(|c| c.header.contains("대표 원본 증거")),
        "Excel 01_탐지해설 sheet must include Representative Raw Sample Evidence column"
    );

    // Dual PowerShell Suite via CLI (`--emit-collect-script` + `--emit-triage-script`)
    let collect_ps1 = dir.join("collect_extra.ps1");
    let triage_ps1 = dir.join("investigate_incident.ps1");
    run_cli(&[
        String::from("analyze"),
        xml_path.display().to_string(),
        String::from("--emit-collect-script"),
        collect_ps1.display().to_string(),
        String::from("--emit-triage-script"),
        triage_ps1.display().to_string(),
        String::from("--non-interactive"),
        String::from("--no-mask-pii"),
        String::from("--quiet"),
    ])?;
    let collect_txt = fs::read_to_string(&collect_ps1).map_err(|e| e.to_string())?;
    let triage_txt = fs::read_to_string(&triage_ps1).map_err(|e| e.to_string())?;
    assert!(collect_txt.contains("Microsoft-Windows-Windows Defender/Operational"));
    assert!(collect_txt.contains("Microsoft-Windows-SMBServer/Security"));
    assert!(collect_txt.contains("Microsoft-Windows-CodeIntegrity/Operational"));
    assert!(triage_txt.contains("fdai.triage.v1"));
    assert!(triage_txt.contains("1131f6ad-9c07-11d1-f79f-00c04fc2dcd2"));
    assert!(triage_txt.contains("SYN-FS01.lab.example"));

    // Round-2 Live Triage Snapshot Ingestion Loop (`fdai_triage_snapshot.jsonl`)
    let triage_jsonl = dir.join("fdai_triage_snapshot.jsonl");
    let mut f = fs::File::create(&triage_jsonl).map_err(|e| e.to_string())?;
    writeln!(
        f,
        r#"{{"schema":"fdai.triage.v1","timestamp_utc":"2026-12-16T05:30:00Z","host":"SYN-DC01","check_id":"TRIAGE-AD-DCSYNC-ACL","severity":"critical","title_en":"Non-DC Principal Holds DCSync ACL","title_ko":"비-DC 계정이 DCSync ACL 보유","target":"LAB\\syn_rogue_svc","actor":"LAB\\syn_rogue_svc","source_ip":"","detail":"ObjectType=1131f6ad-9c07-11d1-f79f-00c04fc2dcd2"}}"#
    )
    .map_err(|e| e.to_string())?;
    let round2_rep = run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![xml_path, triage_jsonl],
        analysis_round: 2,
        quiet: true,
        ..AnalyzeOptions::default()
    })?;
    assert!(
        round2_rep
            .findings
            .iter()
            .any(|f| f.rule_id == "RANSOM-PRE-TRIAGE-ARTIFACT-006" && f.severity == Severity::Critical),
        "Round-2 ingestion must convert fdai.triage.v1 JSONL into RANSOM-PRE-TRIAGE-ARTIFACT-006"
    );

    // P2 #11: Automated 100% Rule Catalog Mapping Regression Test
    // Scan every detector & stats source file and verify NO emitted rule ID falls back to SIG-THREAT-ENGINE-001.
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut emitted_ids: BTreeSet<String> = BTreeSet::new();
    for subdir in ["src/detectors", "src/stats"] {
        let folder = manifest_dir.join(subdir);
        for entry in fs::read_dir(&folder).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            let src = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            for quoted in src.split('"').skip(1).step_by(2) {
                if is_emitted_rule_id_literal(quoted) {
                    emitted_ids.insert(quoted.to_string());
                }
            }
        }
    }
    assert!(
        emitted_ids.len() >= 100,
        "sanity check: expected >=100 emitted rule IDs, found {}",
        emitted_ids.len()
    );
    let mut unmapped = Vec::new();
    for id in &emitted_ids {
        if id.starts_with("SIGMA-") {
            continue;
        }
        let (title_en, _, _, _, _) = lookup_rule_display(id);
        if title_en.contains("FDAI Threat Signature Engine") {
            unmapped.push(id.clone());
        }
    }
    assert!(
        unmapped.is_empty(),
        "every emitted on-prem rule ID MUST exist in rules_catalog (no fallback to SIG-THREAT-ENGINE-001); missing: {unmapped:?}"
    );
    for chain_id in [
        "CHAIN-001",
        "CHAIN-002",
        "CHAIN-003",
        "CHAIN-004",
        "CHAIN-005",
        "CHAIN-006",
        "CHAIN-007",
        "CHAIN-008",
        "CHAIN-009",
        "CHAIN-010",
    ] {
        let (title_en, _, _, _, _) = lookup_rule_display(chain_id);
        assert!(
            !title_en.contains("FDAI Threat Signature Engine"),
            "chain rule `{chain_id}` must resolve cleanly in lookup_rule_display"
        );
    }

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

fn is_emitted_rule_id_literal(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() < 3 {
        return false;
    }
    let prefix = parts[0];
    let last = parts[parts.len() - 1];
    let valid_prefix = matches!(
        prefix,
        "AD" | "WIN" | "EXCH" | "IIS" | "HTTPERR" | "LIN" | "DB" | "EDGE" | "NET" | "INFRA"
            | "WEB" | "K8S" | "RANSOM" | "IOC" | "GEO" | "BEH"
    );
    valid_prefix
        && (last.len() == 3 || last.len() == 4)
        && last.chars().all(|c| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
}
