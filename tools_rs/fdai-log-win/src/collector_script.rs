//! Read-Only Additional Log Collection Script Generator (v4).
//!
//! When evidence gaps are detected during an investigation, generates a safe, 100% read-only
//! PowerShell script (`collect_additional_logs.ps1`) tailored to the exact missing channels and
//! incident targets so an operator can gather corroborating logs cleanly with SHA-256 hashes and
//! feed them straight back into `fdai-log-win`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use crate::model::OnPremAnalysisReport;

/// Render a 100% read-only Windows PowerShell script that collects all missing corroborating logs
/// identified in [`OnPremAnalysisReport::missing_log_requests`], along with SHA-256 custody hashes.
#[must_use]
pub fn render_windows_collector_ps1(report: &OnPremAnalysisReport) -> String {
    let mut gap_ids: BTreeSet<&str> = BTreeSet::new();
    let mut target_hosts: BTreeSet<String> = BTreeSet::new();
    for req in &report.missing_log_requests {
        gap_ids.insert(req.gap_id.as_str());
        for h in &req.target_hosts {
            target_hosts.insert(h.clone());
        }
    }

    let want_all = gap_ids.is_empty();
    let want_ransom_precursor = want_all
        || gap_ids.contains("GAP-REQ-RANSOMWARE-PRECURSOR")
        || !report.ontology_inference.pre_ransomware_stages.is_empty();
    let want_security = want_all
        || want_ransom_precursor
        || gap_ids.contains("GAP-REQ-LATERAL-TARGET")
        || gap_ids.contains("GAP-REQ-WEB-TO-HOST")
        || gap_ids.contains("GAP-REQ-WINDOWS-SECURITY")
        || gap_ids.contains("GAP-REQ-DB-HOST-CORR")
        || gap_ids.contains("GAP-REQ-ANTIFORENSICS");
    let want_ad = want_all
        || want_ransom_precursor
        || gap_ids.contains("GAP-REQ-AD-DC-CHANNELS")
        || gap_ids.contains("GAP-REQ-ANTIFORENSICS");
    let want_iis_httperr = want_all
        || gap_ids.contains("GAP-REQ-IIS-HTTPERR")
        || gap_ids.contains("GAP-REQ-EXCHANGE-CHAIN")
        || gap_ids.contains("GAP-REQ-WEB-TO-HOST");
    let want_exchange = want_all || gap_ids.contains("GAP-REQ-EXCHANGE-CHAIN");
    let want_network_dns = want_all
        || gap_ids.contains("GAP-REQ-C2-FIREWALL-DNS")
        || gap_ids.contains("GAP-REQ-AD-DC-CHANNELS")
        || gap_ids.contains("GAP-REQ-ANTIFORENSICS");

    let mut out = String::with_capacity(4096);
    out.push_str("# ==============================================================================\r\n");
    out.push_str("# FDAI On-Premises Read-Only Additional Log Collector (fdai-log-win)\r\n");
    out.push_str(&format!(
        "# Generated UTC : {} (Analysis Round {})\r\n",
        report.generated_at_utc,
        report.analysis_round.max(1)
    ));
    out.push_str("# Safety        : 100% READ-ONLY (never modifies OS/AD/IIS/Exchange settings)\r\n");
    if !target_hosts.is_empty() {
        let joined: Vec<String> = target_hosts.into_iter().take(12).collect();
        out.push_str(&format!(
            "# Suggested Hosts: {}\r\n",
            joined.join(", ")
        ));
    }
    if !report.missing_log_requests.is_empty() {
        out.push_str("# Missing Evidence Triggers:\r\n");
        for req in &report.missing_log_requests {
            out.push_str(&format!(
                "#   - [{}] {}: {}\r\n",
                req.priority, req.gap_id, req.missing_log_type_en
            ));
        }
    }
    out.push_str("# Usage: Run as Administrator on the target Windows server, then feed the output\r\n");
    out.push_str("#        folder back into fdai-log-win.exe for unified multi-source re-analysis.\r\n");
    out.push_str("# ==============================================================================\r\n\r\n");

    out.push_str("param([ValidateRange(0,36500)][int]$MaxDays = 30, [string]$Role = 'unknown')\r\n");
    out.push_str("$ErrorActionPreference = 'Continue'\r\n");
    out.push_str("$CollectionDays = $MaxDays\r\n");
    out.push_str("$HostName = $env:COMPUTERNAME\r\n");
    out.push_str("$Stamp = Get-Date -Format 'yyyyMMdd_HHmmss'\r\n");
    out.push_str("$BaseDir = if ($PSScriptRoot) { $PSScriptRoot } else { (Get-Location).Path }\r\n");
    out.push_str("$OutDir = Join-Path $BaseDir \"fdai_extra_logs_${HostName}_${Stamp}\"\r\n");
    out.push_str("New-Item -ItemType Directory -Path $OutDir -Force | Out-Null\r\n");
    out.push_str("Write-Host \"[FDAI Collector] Output folder: $OutDir\" -ForegroundColor Cyan\r\n\r\n");

    out.push_str("$FailureFile = Join-Path $OutDir 'collection-failures.txt'\r\n");
    out.push_str("$CollectionResults = [System.Collections.Generic.List[object]]::new()\r\n");
    out.push_str("$RequestedGroups = @()\r\n");
    if want_security { out.push_str("$RequestedGroups += 'security'\r\n"); }
    if want_ad { out.push_str("$RequestedGroups += 'ad'\r\n"); }
    if want_iis_httperr { out.push_str("$RequestedGroups += 'iis'\r\n"); }
    if want_exchange { out.push_str("$RequestedGroups += 'exchange'\r\n"); }
    if want_network_dns { out.push_str("$RequestedGroups += 'network-dns'\r\n"); }
    out.push_str("function Record-CollectionResult([string]$Target, [string]$Kind, [string]$Status, [string]$Reason) { $CollectionResults.Add([pscustomobject]@{target=$Target; kind=$Kind; status=$Status; reason=$Reason; timeUtc=(Get-Date).ToUniversalTime().ToString('o')}) }\r\n");
    out.push_str("function Write-CollectionFailure([string]$Target, [string]$Reason, [string]$Kind='source') { $line = ('[FAIL] ' + $Target + ': ' + $Reason); Record-CollectionResult $Target $Kind 'failed' $Reason; Add-Content -LiteralPath $FailureFile -Value $line; Write-Host $line -ForegroundColor Yellow }\r\n");
    out.push_str("function Export-EvtxSafe([string]$Channel, [string]$FileName) {\r\n");
    out.push_str("    $dest = Join-Path $OutDir $FileName\r\n");
    out.push_str("    try {\r\n");
    out.push_str("        $null = wevtutil gl \"$Channel\" 2>&1\r\n");
    out.push_str("        if ($LASTEXITCODE -ne 0) { Write-CollectionFailure $Channel 'channel unavailable or access denied' 'channel'; return }\r\n");
    out.push_str("        $export = wevtutil epl \"$Channel\" \"$dest\" /ow:true 2>&1\r\n");
    out.push_str("        if ($LASTEXITCODE -ne 0 -or -not (Test-Path $dest)) { Write-CollectionFailure $Channel ('export failed: ' + ($export -join ' ')) 'channel'; return }\r\n");
    out.push_str("        $info = Get-Item -LiteralPath $dest -ErrorAction Stop\r\n");
    out.push_str("        if ($info.Length -eq 0) { Write-CollectionFailure $Channel 'empty export' 'channel'; return }\r\n");
    out.push_str("        Record-CollectionResult $Channel 'channel' 'ok' ''; Write-Host \"  [OK] $Channel -> $FileName\" -ForegroundColor Green\r\n");
    out.push_str("    } catch {\r\n");
    out.push_str("        Write-CollectionFailure $Channel $_.Exception.Message 'channel'\r\n");
    out.push_str("        Write-Host \"  [SKIP] $Channel ($($_.Exception.Message))\" -ForegroundColor Yellow\r\n");
    out.push_str("    }\r\n");
    out.push_str("}\r\n\r\n");

    out.push_str("function Copy-DirSafe([string]$Src, [string]$SubName, [int]$MaxDays = 30) {\r\n");
    out.push_str("    if (-not (Test-Path $Src)) { Write-CollectionFailure $Src 'directory unavailable'; return }\r\n");
    out.push_str("    $dest = Join-Path $OutDir $SubName\r\n");
    out.push_str("    New-Item -ItemType Directory -Path $dest -Force | Out-Null\r\n");
    out.push_str("    $cutoff = if ($CollectionDays -eq 0) { [datetime]::MinValue } else { (Get-Date).AddDays(-$CollectionDays) }\r\n");
    out.push_str("    $failed = 0\r\n");
    out.push_str("    $enumErrors = @()\r\n");
    out.push_str("    try { $items = @(Get-ChildItem -Path $Src -File -Recurse -ErrorAction SilentlyContinue -ErrorVariable +enumErrors | Where-Object { $_.LastWriteTime -ge $cutoff }) } catch { Write-CollectionFailure $Src $_.Exception.Message; return }\r\n");
    out.push_str("    $enumErrors | ForEach-Object { Write-CollectionFailure $Src $_.Exception.Message }\r\n");
    out.push_str("    $failed = $enumErrors.Count\r\n");
    out.push_str("    if ($items.Count -eq 0 -and $enumErrors.Count -eq 0) { Write-CollectionFailure $Src 'no files in requested window' }\r\n");
    out.push_str("    $items | ForEach-Object {\r\n");
    out.push_str("        $source = $_.FullName\r\n");
    out.push_str("        try {\r\n");
    out.push_str("            $rel = $source.Substring($Src.Length).TrimStart('\\','/')\r\n");
    out.push_str("            $target = Join-Path $dest $rel\r\n");
    out.push_str("            $parent = Split-Path $target -Parent\r\n");
    out.push_str("            if (-not (Test-Path $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }\r\n");
    out.push_str("            Copy-Item -LiteralPath $source -Destination $target -Force -ErrorAction Stop\r\n");
    out.push_str("        } catch { $failed++; Write-CollectionFailure $source $_.Exception.Message }\r\n");
    out.push_str("    }\r\n");
    out.push_str("    if ($failed -eq 0 -and $items.Count -gt 0) { Write-Host \"  [OK] Copied $Src -> $SubName\" -ForegroundColor Green } elseif ($items.Count -gt 0) { Write-Host \"  [PARTIAL] Copied readable files from $Src -> $SubName\" -ForegroundColor Yellow }\r\n");
    out.push_str("}\r\n\r\n");

    if want_security {
        out.push_str("# 1) Core Windows Security, Process, PowerShell & Lateral Movement Channels\r\n");
        for (chan, file) in [
            ("Security", "Security.evtx"),
            ("System", "System.evtx"),
            ("Application", "Application.evtx"),
            ("Microsoft-Windows-Sysmon/Operational", "Sysmon_Operational.evtx"),
            ("Microsoft-Windows-PowerShell/Operational", "PowerShell_Operational.evtx"),
            ("Windows PowerShell", "Windows_PowerShell.evtx"),
            ("Microsoft-Windows-TerminalServices-LocalSessionManager/Operational", "RDP_LocalSessionManager.evtx"),
            ("Microsoft-Windows-TerminalServices-RemoteConnectionManager/Operational", "RDP_RemoteConnectionManager.evtx"),
            ("Microsoft-Windows-TerminalServices-RDPClient/Operational", "RDP_Client_Outbound.evtx"),
            ("Microsoft-Windows-WinRM/Operational", "WinRM_Operational.evtx"),
            ("Microsoft-Windows-WMI-Activity/Operational", "WMI_Activity_Operational.evtx"),
            ("Microsoft-Windows-TaskScheduler/Operational", "TaskScheduler_Operational.evtx"),
            ("Microsoft-Windows-Windows Defender/Operational", "Defender_Operational.evtx"),
            ("Microsoft-Windows-SMBServer/Security", "SMBServer_Security.evtx"),
            ("Microsoft-Windows-SMBServer/Audit", "SMBServer_Audit.evtx"),
            ("Microsoft-Windows-SMBClient/Security", "SMBClient_Security.evtx"),
            ("Microsoft-Windows-Bits-Client/Operational", "BitsClient_Operational.evtx"),
            ("Microsoft-Windows-CodeIntegrity/Operational", "CodeIntegrity_Operational.evtx"),
            ("Microsoft-Windows-AppLocker/EXE and DLL", "AppLocker_EXE_DLL.evtx"),
            ("Microsoft-Windows-DNS-Client/Operational", "DNS_Client_Operational.evtx"),
        ] {
            out.push_str(&format!("Export-EvtxSafe '{chan}' '{file}'\r\n"));
        }
        out.push_str("\r\n# Collect PowerShell ConsoleHost_history.txt across user profiles (read-only)\r\n");
        out.push_str("$PsHistDir = Join-Path $OutDir 'PowerShell_History'\r\n");
        out.push_str("New-Item -ItemType Directory -Path $PsHistDir -Force | Out-Null\r\n");
        out.push_str("Get-ChildItem 'C:\\Users\\*\\AppData\\Roaming\\Microsoft\\Windows\\PowerShell\\PSReadLine\\ConsoleHost_history.txt' -ErrorAction SilentlyContinue | ForEach-Object {\r\n");
        out.push_str("    $u = ($_.FullName -split '\\\\')[2]\r\n");
        out.push_str("    Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $PsHistDir \"${u}_ConsoleHost_history.txt\") -Force -ErrorAction SilentlyContinue\r\n");
        out.push_str("}\r\n\r\n");
    }

    if want_ad {
        out.push_str("# 2) Active Directory / ADCS / NTLM / DNS Server Channels\r\n");
        for (chan, file) in [
            ("Directory Service", "Directory_Service.evtx"),
            ("DNS Server", "DNS_Server.evtx"),
            ("Microsoft-Windows-NTLM/Operational", "NTLM_Operational.evtx"),
            ("AD FS/Admin", "ADFS_Admin.evtx"),
            ("DFS Replication", "DFS_Replication.evtx"),
        ] {
            out.push_str(&format!("Export-EvtxSafe '{chan}' '{file}'\r\n"));
        }
        out.push_str("\r\n");
    }

    if want_iis_httperr {
        out.push_str("# 3) IIS W3C & HTTP.sys HTTPERR Logs (last 30 days)\r\n");
        out.push_str("Copy-DirSafe 'C:\\inetpub\\logs\\LogFiles' 'IIS_LogFiles' 30\r\n");
        out.push_str("Copy-DirSafe 'C:\\Windows\\System32\\LogFiles\\HTTPERR' 'HTTPERR' 30\r\n\r\n");
    }

    if want_exchange {
        out.push_str("# 4) Exchange Server Forensics Channels (last 30 days)\r\n");
        out.push_str("$ExchRoot = if ($env:ExchangeInstallPath) { $env:ExchangeInstallPath } else { 'C:\\Program Files\\Microsoft\\Exchange Server\\V15' }\r\n");
        out.push_str("Copy-DirSafe (Join-Path $ExchRoot 'Logging\\HttpProxy') 'Exchange_HttpProxy' 30\r\n");
        out.push_str("Copy-DirSafe (Join-Path $ExchRoot 'Logging\\CmdletInfra') 'Exchange_CmdletInfra' 30\r\n");
        out.push_str("Copy-DirSafe (Join-Path $ExchRoot 'TransportRoles\\Logs\\MessageTracking') 'Exchange_MessageTracking' 30\r\n\r\n");
    }

    if want_network_dns {
        out.push_str("# 5) Windows Firewall (pfirewall.log) & DNS Debug Logs\r\n");
        out.push_str("Copy-DirSafe 'C:\\Windows\\System32\\LogFiles\\Firewall' 'Windows_Firewall' 30\r\n");
        out.push_str("Copy-DirSafe 'C:\\Windows\\System32\\dns' 'Windows_DNS_Debug' 30\r\n\r\n");
    }

    out.push_str("# 6) Lightweight Point-in-Time Triage Snapshots (100% read-only)\r\n");
    out.push_str("try { w32tm /query /status | Out-File -FilePath (Join-Path $OutDir 'clock_status.txt') -Encoding utf8 } catch {}\r\n");
    out.push_str("try { netstat -ano | Out-File -FilePath (Join-Path $OutDir 'netstat_ano.txt') -Encoding utf8 } catch {}\r\n");
    out.push_str("try { schtasks /query /v /fo csv | Out-File -FilePath (Join-Path $OutDir 'schtasks_v.csv') -Encoding utf8 } catch {}\r\n");
    out.push_str("try { vssadmin list shadows | Out-File -FilePath (Join-Path $OutDir 'vss_shadows.txt') -Encoding utf8 } catch {}\r\n");
    out.push_str("try { Get-MpPreference | Select-Object ExclusionPath,ExclusionProcess,ExclusionExtension,DisableRealtimeMonitoring,DisableBehaviorMonitoring | ConvertTo-Json -Depth 4 | Out-File -FilePath (Join-Path $OutDir 'defender_preferences.json') -Encoding utf8 } catch {}\r\n");
    out.push_str("try { driverquery /v /fo csv | Out-File -FilePath (Join-Path $OutDir 'loaded_drivers.csv') -Encoding utf8 } catch {}\r\n");
    if want_ad {
        out.push_str("try { if (Test-Path 'C:\\Windows\\SYSVOL\\sysvol') { Get-ChildItem 'C:\\Windows\\SYSVOL\\sysvol' -Recurse -Include 'ScheduledTasks.xml','Services.xml','Groups.xml','*.ps1','*.bat','*.exe' -ErrorAction SilentlyContinue | Select-Object FullName,Length,CreationTimeUtc,LastWriteTimeUtc | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $OutDir 'sysvol_exec_inventory.csv') } } catch {}\r\n");
    }
    out.push_str("\r\n");

    out.push_str("try { $audit = auditpol /get /category:* 2>&1; if ($LASTEXITCODE -eq 0) { $audit | Out-File -FilePath (Join-Path $OutDir 'audit-policy.txt') -Encoding utf8; Record-CollectionResult 'auditpol' 'audit' 'ok' '' } else { Write-CollectionFailure 'auditpol' ($audit -join ' ') 'audit' } } catch { Write-CollectionFailure 'auditpol' $_.Exception.Message 'audit' }\r\n");
    out.push_str("$manifest = [ordered]@{host=$HostName; role=$Role; maxDays=$CollectionDays; requestedGroups=$RequestedGroups; results=$CollectionResults.ToArray()}\r\n");
    out.push_str("$manifest | ConvertTo-Json -Depth 6 | Out-File -FilePath (Join-Path $OutDir 'collection-manifest.json') -Encoding utf8\r\n");
    out.push_str("# 7) Evidence Integrity: Record SHA-256 Chain-of-Custody Manifest\r\n");
    out.push_str("$Manifest = Join-Path $OutDir 'SHA256_MANIFEST.txt'\r\n");
    out.push_str("Get-ChildItem -Path $OutDir -File -Recurse | Where-Object { $_.Name -ne 'SHA256_MANIFEST.txt' } | ForEach-Object {\r\n");
    out.push_str("    $h = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLower()\r\n");
    out.push_str("    \"$h  $($_.FullName.Substring($OutDir.Length + 1))\"\r\n");
    out.push_str("} | Out-File -FilePath $Manifest -Encoding utf8\r\n\r\n");

    out.push_str("Write-Host \"\" \r\n");
    out.push_str("Write-Host \"[DONE] Collected logs saved to: $OutDir\" -ForegroundColor Green\r\n");
    out.push_str("Write-Host \"       Pass this folder into fdai-log-win.exe to run unified re-analysis.\" -ForegroundColor Cyan\r\n");
    out
}

#[cfg(test)]
#[test]
fn collector_preserves_failures_and_requested_window() {
    let report = crate::detectors::OnPremStreamingEngine::new(None, None, 20).finalize(0);
    let script = render_windows_collector_ps1(&report);
    assert!(script.contains("param([ValidateRange(0,36500)][int]$MaxDays = 30, [string]$Role = 'unknown')"));
    assert!(script.contains("collection-manifest.json"));
    assert!(script.contains("requestedGroups=$RequestedGroups"));
    assert!(script.contains("Record-CollectionResult $Channel 'channel' 'ok'"));
    assert!(script.contains("auditpol /get /category:*"));
    assert!(script.contains("$CollectionDays -eq 0"));
    assert!(script.contains("collection-failures.txt"));
    assert!(script.contains("channel unavailable or access denied"));
    assert!(script.contains("empty export"));
    assert!(script.contains("Write-CollectionFailure $source $_.Exception.Message"));
    assert!(script.contains("Copy-Item -LiteralPath $source -Destination $target -Force -ErrorAction Stop"));
    assert!(script.contains("-ErrorAction SilentlyContinue -ErrorVariable +enumErrors"));
    assert!(script.contains("$failed = $enumErrors.Count"));
    assert!(script.contains("[PARTIAL]"));
}

/// Escape a dynamic string safely for inclusion inside a PowerShell single-quoted literal `'...'`.
fn ps_single_quote(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|&c| !c.is_control() && c != '\r' && c != '\n')
        .take(128)
        .collect();
    format!("'{}'", clean.replace('\'', "''"))
}

/// Render a 100% read-only, evidence-tailored Windows PowerShell Live Incident & Pre-Ransomware
/// Triage script (`investigate_incident.ps1`) parameterized with the suspect accounts, IPs, and
/// hosts discovered in `report`. Produces `fdai_triage_snapshot.jsonl` (`schema: fdai.triage.v1`)
/// which can be fed straight back into `fdai-log-win` for Round-2 correlated analysis.
#[must_use]
pub fn render_windows_triage_ps1(report: &OnPremAnalysisReport) -> String {
    let mut suspect_accounts: BTreeSet<String> = BTreeSet::new();
    let mut suspect_ips: BTreeSet<String> = BTreeSet::new();
    let mut suspect_hosts: BTreeSet<String> = BTreeSet::new();

    for ap in report.actor_profiles.iter().take(12) {
        let a = ap.actor.trim();
        if !a.is_empty() && a != "-" && !a.eq_ignore_ascii_case("system") {
            suspect_accounts.insert(a.to_string());
        }
    }
    for ip in report.ip_profiles.iter().take(12) {
        let s = ip.ip.trim();
        if !s.is_empty() && s != "-" {
            suspect_ips.insert(s.to_string());
        }
    }
    for hp in report.host_profiles.iter().take(12) {
        let h = hp.host.trim();
        if !h.is_empty() && h != "-" {
            suspect_hosts.insert(h.to_string());
        }
    }

    let acct_arr = if suspect_accounts.is_empty() {
        String::from("@()")
    } else {
        format!(
            "@({})",
            suspect_accounts
                .iter()
                .map(|s| ps_single_quote(s))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let ip_arr = if suspect_ips.is_empty() {
        String::from("@()")
    } else {
        format!(
            "@({})",
            suspect_ips
                .iter()
                .map(|s| ps_single_quote(s))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let host_arr = if suspect_hosts.is_empty() {
        String::from("@()")
    } else {
        format!(
            "@({})",
            suspect_hosts
                .iter()
                .map(|s| ps_single_quote(s))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };

    let mut out = String::with_capacity(14_000);
    out.push_str("# ==============================================================================\r\n");
    out.push_str("# FDAI Tailored Pre-Ransomware & AD Live Forensic Triage Script (fdai-log-win)\r\n");
    out.push_str(&format!(
        "# Generated UTC : {} (Analysis Round {}, Verdict: {})\r\n",
        report.generated_at_utc,
        report.analysis_round.max(1),
        report.verdict.label(fdai_contracts::xlsx_workbook::WorkbookLocale::En),
    ));
    out.push_str("# Safety        : 100% READ-ONLY — NEVER modifies AD, GPO, Defender, Services, or Files\r\n");
    out.push_str("# Round-2 Loop  : Outputs fdai_triage_snapshot.jsonl (schema: fdai.triage.v1)\r\n");
    out.push_str("#                 Feed the output folder back into fdai-log-win for unified Round-2 report.\r\n");
    out.push_str("# ==============================================================================\r\n\r\n");

    out.push_str("$ErrorActionPreference = 'Continue'\r\n");
    out.push_str("$HostName = $env:COMPUTERNAME\r\n");
    out.push_str("$Stamp = Get-Date -Format 'yyyyMMdd_HHmmss'\r\n");
    out.push_str("$BaseDir = if ($PSScriptRoot) { $PSScriptRoot } else { (Get-Location).Path }\r\n");
    out.push_str("$OutDir = Join-Path $BaseDir \"fdai_triage_${HostName}_${Stamp}\"\r\n");
    out.push_str("New-Item -ItemType Directory -Path $OutDir -Force | Out-Null\r\n");
    out.push_str("$JsonlPath = Join-Path $OutDir 'fdai_triage_snapshot.jsonl'\r\n");
    out.push_str("$SummaryPath = Join-Path $OutDir 'TRIAGE_SUMMARY.txt'\r\n");
    out.push_str(&format!("$SuspectAccounts = {acct_arr}\r\n"));
    out.push_str(&format!("$SuspectIPs      = {ip_arr}\r\n"));
    out.push_str(&format!("$SuspectHosts    = {host_arr}\r\n\r\n"));

    out.push_str("$script:FindingsCount = 0\r\n");
    out.push_str("function Emit-TriageFinding {\r\n");
    out.push_str("    param([string]$CheckId, [string]$Severity, [string]$TitleEn, [string]$TitleKo, [string]$Target, [string]$Detail, [string]$Actor = '', [string]$SourceIp = '')\r\n");
    out.push_str("    $script:FindingsCount++\r\n");
    out.push_str("    $rec = [ordered]@{\r\n");
    out.push_str("        schema        = 'fdai.triage.v1'\r\n");
    out.push_str("        timestamp_utc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')\r\n");
    out.push_str("        host          = $HostName\r\n");
    out.push_str("        check_id      = $CheckId\r\n");
    out.push_str("        severity      = $Severity\r\n");
    out.push_str("        title_en      = $TitleEn\r\n");
    out.push_str("        title_ko      = $TitleKo\r\n");
    out.push_str("        target        = $Target\r\n");
    out.push_str("        actor         = $Actor\r\n");
    out.push_str("        source_ip     = $SourceIp\r\n");
    out.push_str("        detail        = $Detail\r\n");
    out.push_str("    }\r\n");
    out.push_str("    ($rec | ConvertTo-Json -Compress) | Out-File -FilePath $JsonlPath -Append -Encoding utf8\r\n");
    out.push_str("    $line = \"[$($Severity.ToUpper())] [$CheckId] $TitleKo ($Target) :: $Detail\"\r\n");
    out.push_str("    $line | Out-File -FilePath $SummaryPath -Append -Encoding utf8\r\n");
    out.push_str("    $color = if ($Severity -eq 'critical') { 'Red' } elseif ($Severity -eq 'high') { 'Yellow' } else { 'Cyan' }\r\n");
    out.push_str("    Write-Host \"  $line\" -ForegroundColor $color\r\n");
    out.push_str("}\r\n\r\n");

    out.push_str("Write-Host \"[FDAI Triage] Starting 100% read-only Pre-Ransomware & AD Live Investigation on $HostName\" -ForegroundColor Cyan\r\n\r\n");

    // Check 1: SYSVOL / GPO ScheduledTasks.xml & Scripts Audit
    out.push_str("# [1/8] SYSVOL GPO ScheduledTasks.xml / Services.xml / Startup Scripts Audit\r\n");
    out.push_str("Write-Host '[1/8] Checking SYSVOL GPO execution files...' -ForegroundColor Gray\r\n");
    out.push_str("$SysvolRoots = @('C:\\Windows\\SYSVOL\\sysvol', \"\\\\$env:USERDNSDOMAIN\\SYSVOL\") | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1\r\n");
    out.push_str("if ($SysvolRoots) {\r\n");
    out.push_str("    $recentCutoff = (Get-Date).AddDays(-14)\r\n");
    out.push_str("    $gpoFiles = Get-ChildItem -Path $SysvolRoots -Recurse -File -Include 'ScheduledTasks.xml','Services.xml','Groups.xml','*.ps1','*.bat','*.exe','*.dll' -ErrorAction SilentlyContinue\r\n");
    out.push_str("    $gpoFiles | Select-Object FullName,Length,CreationTimeUtc,LastWriteTimeUtc | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $OutDir 'sysvol_gpo_files.csv')\r\n");
    out.push_str("    foreach ($f in $gpoFiles) {\r\n");
    out.push_str("        if ($f.LastWriteTime -ge $recentCutoff -and $f.Extension -in '.xml','.ps1','.bat','.exe','.dll') {\r\n");
    out.push_str("            $snippet = ''\r\n");
    out.push_str("            if ($f.Extension -in '.xml','.ps1','.bat') {\r\n");
    out.push_str("                try { $snippet = (Get-Content -LiteralPath $f.FullName -TotalCount 40 -ErrorAction SilentlyContinue) -join ' ' } catch {}\r\n");
    out.push_str("                if ($snippet.Length -gt 220) { $snippet = $snippet.Substring(0,220) }\r\n");
    out.push_str("            }\r\n");
    out.push_str("            $sev = if ($f.Name -ieq 'ScheduledTasks.xml' -or $f.Extension -in '.exe','.dll') { 'critical' } else { 'high' }\r\n");
    out.push_str("            Emit-TriageFinding -CheckId 'TRIAGE-SYSVOL-GPO' -Severity $sev -TitleEn 'Recently modified SYSVOL GPO execution file' -TitleKo '최근 14일 내 변경된 SYSVOL GPO 실행 파일' -Target $f.FullName -Detail \"LastWriteUtc=$($f.LastWriteTimeUtc.ToString('u')) Size=$($f.Length) Preview=$snippet\"\r\n");
    out.push_str("        }\r\n");
    out.push_str("    }\r\n");
    out.push_str("}\r\n\r\n");

    // Check 2: Defender Exclusions & Tamper Protection
    out.push_str("# [2/8] Windows Defender Exclusions & Real-Time Protection Audit\r\n");
    out.push_str("Write-Host '[2/8] Checking Windows Defender exclusions & protection state...' -ForegroundColor Gray\r\n");
    out.push_str("try {\r\n");
    out.push_str("    $mp = Get-MpPreference -ErrorAction Stop\r\n");
    out.push_str("    $mp | Select-Object ExclusionPath,ExclusionProcess,ExclusionExtension,DisableRealtimeMonitoring,DisableBehaviorMonitoring,DisableIOAVProtection | ConvertTo-Json -Depth 4 | Out-File (Join-Path $OutDir 'defender_preferences.json') -Encoding utf8\r\n");
    out.push_str("    if ($mp.DisableRealtimeMonitoring -eq $true -or $mp.DisableBehaviorMonitoring -eq $true) {\r\n");
    out.push_str("        Emit-TriageFinding -CheckId 'TRIAGE-DEFENDER-OFF' -Severity 'critical' -TitleEn 'Windows Defender Real-Time/Behavior Monitoring Disabled' -TitleKo 'Windows Defender 실시간/행위 감시 비활성화 상태' -Target $HostName -Detail \"DisableRealtime=$($mp.DisableRealtimeMonitoring) DisableBehavior=$($mp.DisableBehaviorMonitoring)\"\r\n");
    out.push_str("    }\r\n");
    out.push_str("    if ($mp.ExclusionPath -and $mp.ExclusionPath.Count -gt 0) {\r\n");
    out.push_str("        $broad = $mp.ExclusionPath | Where-Object { $_ -match '^[A-Za-z]:\\\\?$|^C:\\\\(Windows|Users|ProgramData|Temp)|^\\\\\\\\' }\r\n");
    out.push_str("        if ($broad) {\r\n");
    out.push_str("            Emit-TriageFinding -CheckId 'TRIAGE-DEFENDER-EXCL' -Severity 'critical' -TitleEn 'Broad/Suspicious Defender Exclusion Paths Found' -TitleKo '광범위/의심 Defender 예외 경로 탐지' -Target ($broad -join '; ') -Detail \"TotalExclusions=$($mp.ExclusionPath.Count)\"\r\n");
    out.push_str("        }\r\n");
    out.push_str("    }\r\n");
    out.push_str("} catch {}\r\n\r\n");

    // Check 3: VSS Shadow Copies, Recovery & Backup/DB Services
    out.push_str("# [3/8] VSS Shadow Copies, Boot Recovery & Backup/DB Service Integrity\r\n");
    out.push_str("Write-Host '[3/8] Checking VSS shadows, bcdedit recovery & backup services...' -ForegroundColor Gray\r\n");
    out.push_str("try {\r\n");
    out.push_str("    $vss = (vssadmin list shadows 2>&1) -join \"`n\"\r\n");
    out.push_str("    $vss | Out-File (Join-Path $OutDir 'vss_shadows.txt') -Encoding utf8\r\n");
    out.push_str("    if ($vss -match 'No items found|항목이 없습니다') {\r\n");
    out.push_str("        Emit-TriageFinding -CheckId 'TRIAGE-VSS-EMPTY' -Severity 'high' -TitleEn 'Zero Volume Shadow Copies Present' -TitleKo '볼륨 섀도 복사본(VSS) 0건 상태' -Target $HostName -Detail 'vssadmin list shadows returned zero shadow copies — verify backup isolation and recent VSS deletion'\r\n");
    out.push_str("    }\r\n");
    out.push_str("    $bcd = (bcdedit /enum '{current}' 2>&1) -join ' '\r\n");
    out.push_str("    if ($bcd -match 'recoveryenabled\\s+No|safeboot') {\r\n");
    out.push_str("        Emit-TriageFinding -CheckId 'TRIAGE-BCD-SABOTAGE' -Severity 'critical' -TitleEn 'Boot Recovery Disabled or SafeBoot Configured' -TitleKo '부팅 복구 비활성화 또는 안전모드 강제 설정 탐지' -Target $HostName -Detail $bcd\r\n");
    out.push_str("    }\r\n");
    out.push_str("    $disabledCrit = Get-Service -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'Veeam|BackupExec|Acronis|CommVault|WinDefend|VSS|wbengine|MSSQL|MSExchange' -and $_.StartType -eq 'Disabled' }\r\n");
    out.push_str("    foreach ($s in $disabledCrit) {\r\n");
    out.push_str("        Emit-TriageFinding -CheckId 'TRIAGE-SVC-DISABLED' -Severity 'high' -TitleEn 'Critical Backup/Security Service Disabled' -TitleKo '핵심 백업/보안 서비스 사용 안 함(Disabled) 상태' -Target $s.Name -Detail \"Status=$($s.Status) StartType=$($s.StartType)\"\r\n");
    out.push_str("    }\r\n");
    out.push_str("} catch {}\r\n\r\n");

    // Check 4: Active RMM & Exfiltration Tool Hunt
    out.push_str("# [4/8] Active RMM & Exfiltration Tool Hunt (Processes & Services)\r\n");
    out.push_str("Write-Host '[4/8] Hunting active RMM / tunneling / exfiltration tools...' -ForegroundColor Gray\r\n");
    out.push_str("$RmmRegex = 'anydesk|rustdesk|screenconnect|splashtop|atera|meshagent|tacticalrmm|pulseway|syncro|rclone|megasync|chisel|frpc|ngrok|cloudflared|ligolo'\r\n");
    out.push_str("Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match $RmmRegex } | ForEach-Object {\r\n");
    out.push_str("    Emit-TriageFinding -CheckId 'TRIAGE-RMM-PROC' -Severity 'high' -TitleEn 'Active RMM / Exfil / Tunneling Process' -TitleKo '실행 중인 RMM/터널링/유출 도구 프로세스 탐지' -Target $_.ProcessName -Detail \"PID=$($_.Id) Path=$($_.Path)\"\r\n");
    out.push_str("}\r\n");
    out.push_str("Get-Service -ErrorAction SilentlyContinue | Where-Object { $_.Name -match $RmmRegex -or $_.DisplayName -match $RmmRegex } | ForEach-Object {\r\n");
    out.push_str("    Emit-TriageFinding -CheckId 'TRIAGE-RMM-SVC' -Severity 'high' -TitleEn 'Installed RMM Remote Access Service' -TitleKo '설치된 원격 제어(RMM) 서비스 탐지' -Target $_.Name -Detail \"Display=$($_.DisplayName) Status=$($_.Status)\"\r\n");
    out.push_str("}\r\n\r\n");

    // Check 5: Suspect AD Accounts, Privileged Groups & Replication ACL (`1131f6ad`) Audit
    out.push_str("# [5/8] Active Directory Suspect Accounts, Privileged Groups & DCSync Replication ACL Audit\r\n");
    out.push_str("Write-Host '[5/8] Inspecting AD privileged groups, suspect accounts & DCSync ACLs...' -ForegroundColor Gray\r\n");
    out.push_str("if (Get-Module -ListAvailable -Name ActiveDirectory) {\r\n");
    out.push_str("    try {\r\n");
    out.push_str("        Import-Module ActiveDirectory -ErrorAction Stop\r\n");
    out.push_str("        foreach ($grp in @('Domain Admins','Enterprise Admins','Schema Admins','Administrators','Backup Operators')) {\r\n");
    out.push_str("            try {\r\n");
    out.push_str("                Get-ADGroupMember -Identity $grp -ErrorAction SilentlyContinue | Select-Object @{n='Group';e={$grp}},SamAccountName,ObjectClass,DistinguishedName | Export-Csv -Append -NoTypeInformation -Encoding UTF8 (Join-Path $OutDir 'ad_privileged_groups.csv')\r\n");
    out.push_str("            } catch {}\r\n");
    out.push_str("        }\r\n");
    out.push_str("        foreach ($acct in $SuspectAccounts) {\r\n");
    out.push_str("            $sam = ($acct -split '\\\\')[-1]\r\n");
    out.push_str("            try {\r\n");
    out.push_str("                $u = Get-ADUser -Identity $sam -Properties PasswordLastSet,LastLogonDate,AdminCount,ServicePrincipalName,TrustedForDelegation,SIDHistory,Enabled,MemberOf -ErrorAction SilentlyContinue\r\n");
    out.push_str("                if ($u) {\r\n");
    out.push_str("                    $u | Select-Object SamAccountName,Enabled,AdminCount,PasswordLastSet,LastLogonDate,TrustedForDelegation | Export-Csv -Append -NoTypeInformation -Encoding UTF8 (Join-Path $OutDir 'suspect_ad_accounts.csv')\r\n");
    out.push_str("                }\r\n");
    out.push_str("            } catch {}\r\n");
    out.push_str("        }\r\n");
    out.push_str("        # Audit Domain Root for non-DC principals holding DS-Replication-Get-Changes-All (1131f6ad)\r\n");
    out.push_str("        $dom = (Get-ADDomain).DistinguishedName\r\n");
    out.push_str("        $acl = Get-Acl \"AD:$dom\"\r\n");
    out.push_str("        $dcsyncAces = $acl.Access | Where-Object { $_.ObjectType -eq [Guid]'1131f6ad-9c07-11d1-f79f-00c04fc2dcd2' -and $_.IdentityReference -notmatch 'Domain Controllers|Enterprise Domain Controllers|SYSTEM|Administrators' }\r\n");
    out.push_str("        foreach ($ace in $dcsyncAces) {\r\n");
    out.push_str("            Emit-TriageFinding -CheckId 'TRIAGE-AD-DCSYNC-ACL' -Severity 'critical' -TitleEn 'Non-DC Principal Holds DCSync (1131f6ad) Right on Domain Root' -TitleKo '비-DC 계정이 도메인 루트에 DCSync(1131f6ad) 권한 보유' -Target $ace.IdentityReference.Value -Actor $ace.IdentityReference.Value -Detail \"Rights=$($ace.ActiveDirectoryRights) ObjectType=$($ace.ObjectType)\"\r\n");
    out.push_str("        }\r\n");
    out.push_str("    } catch {}\r\n");
    out.push_str("}\r\n\r\n");

    // Check 6: Live SMB / RDP / TCP Sessions Matching Suspect IPs
    out.push_str("# [6/8] Active SMB Sessions, Open Files & Network Connections\r\n");
    out.push_str("Write-Host '[6/8] Inspecting active SMB sessions & TCP connections...' -ForegroundColor Gray\r\n");
    out.push_str("try { Get-SmbSession -ErrorAction SilentlyContinue | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $OutDir 'active_smb_sessions.csv') } catch {}\r\n");
    out.push_str("try { Get-NetTCPConnection -State Established -ErrorAction SilentlyContinue | Select-Object LocalAddress,LocalPort,RemoteAddress,RemotePort,OwningProcess | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $OutDir 'active_tcp_connections.csv') } catch {}\r\n");
    out.push_str("if ($SuspectIPs.Count -gt 0) {\r\n");
    out.push_str("    try {\r\n");
    out.push_str("        Get-NetTCPConnection -State Established -ErrorAction SilentlyContinue | Where-Object { $SuspectIPs -contains $_.RemoteAddress } | ForEach-Object {\r\n");
    out.push_str("            $pName = (Get-Process -Id $_.OwningProcess -ErrorAction SilentlyContinue).ProcessName\r\n");
    out.push_str("            Emit-TriageFinding -CheckId 'TRIAGE-LIVE-SUSPECT-CONN' -Severity 'critical' -TitleEn 'Active TCP Connection to Incident Suspect IP' -TitleKo '사고 의심 IP와의 실시간 활성 TCP 연결 확인' -Target \"$($_.RemoteAddress):$($_.RemotePort)\" -SourceIp $_.RemoteAddress -Detail \"LocalPort=$($_.LocalPort) Process=$pName (PID=$($_.OwningProcess))\"\r\n");
    out.push_str("        }\r\n");
    out.push_str("    } catch {}\r\n");
    out.push_str("}\r\n\r\n");

    // Check 7: WMI Permanent Subscriptions & Recent Non-Microsoft Scheduled Tasks
    out.push_str("# [7/8] WMI Permanent Event Subscriptions & Scheduled Task Persistence\r\n");
    out.push_str("Write-Host '[7/8] Checking WMI persistence & non-Microsoft scheduled tasks...' -ForegroundColor Gray\r\n");
    out.push_str("try {\r\n");
    out.push_str("    $wmiConsumers = Get-CimInstance -Namespace root\\subscription -ClassName __EventConsumer -ErrorAction SilentlyContinue | Where-Object { $_.Name -notmatch 'SCM Event Log Consumer' }\r\n");
    out.push_str("    foreach ($c in $wmiConsumers) {\r\n");
    out.push_str("        Emit-TriageFinding -CheckId 'TRIAGE-WMI-PERSIST' -Severity 'high' -TitleEn 'Custom WMI Permanent Event Consumer Detected' -TitleKo '비표준 WMI 영구 이벤트 구독(지속성) 탐지' -Target $c.Name -Detail ($c | Out-String).Trim()\r\n");
    out.push_str("    }\r\n");
    out.push_str("    Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object { $_.TaskPath -notlike '\\Microsoft\\*' } | Select-Object TaskName,TaskPath,State | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $OutDir 'non_ms_scheduled_tasks.csv')\r\n");
    out.push_str("} catch {}\r\n\r\n");

    // Check 8: BYOVD Drivers, LSASS RunAsPPL, SMB Signing & Netlogon Hardening
    out.push_str("# [8/8] BYOVD Vulnerable Drivers, LSASS Protection, SMB Signing & Netlogon Hardening\r\n");
    out.push_str("Write-Host '[8/8] Auditing loaded BYOVD drivers & OS hardening posture...' -ForegroundColor Gray\r\n");
    out.push_str("try {\r\n");
    out.push_str("    $drvCsv = driverquery /v /fo csv 2>$null\r\n");
    out.push_str("    $drvCsv | Out-File (Join-Path $OutDir 'loaded_drivers.csv') -Encoding utf8\r\n");
    out.push_str("    $byovdHits = $drvCsv | Select-String -Pattern 'RTCore64|dbutil_2_3|procexp152|truesight|zamguard|aswArPot|BdApiUtil|iqvw64e|gmer64' -AllMatches\r\n");
    out.push_str("    foreach ($m in $byovdHits) {\r\n");
    out.push_str("        Emit-TriageFinding -CheckId 'TRIAGE-BYOVD-DRIVER' -Severity 'critical' -TitleEn 'Known BYOVD Vulnerable Kernel Driver Loaded' -TitleKo '알려진 BYOVD 취약 커널 드라이버 로드 확인' -Target $HostName -Detail $m.Line\r\n");
    out.push_str("    }\r\n");
    out.push_str("    $ppl = (Get-ItemProperty 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Lsa' -Name RunAsPPL -ErrorAction SilentlyContinue).RunAsPPL\r\n");
    out.push_str("    $nlFull = (Get-ItemProperty 'HKLM:\\SYSTEM\\CurrentControlSet\\Services\\Netlogon\\Parameters' -Name FullSecureChannelProtection -ErrorAction SilentlyContinue).FullSecureChannelProtection\r\n");
    out.push_str("    \"Host=$HostName RunAsPPL=$ppl FullSecureChannelProtection=$nlFull SuspectHosts=$($SuspectHosts -join ',')\" | Out-File (Join-Path $OutDir 'hardening_posture.txt') -Encoding utf8\r\n");
    out.push_str("} catch {}\r\n\r\n");

    // Active Inference Max-EIG Epistemic Probes (100% Read-Only; execution_authority=false)
    if !report.invariant_defense.epistemic_probe_plans.is_empty() {
        out.push_str("# [Max-EIG] Active Inference Read-Only Epistemic Corroboration Probes\r\n");
        out.push_str("Write-Host '[Max-EIG] Running highest-information-gain read-only corroboration probes...' -ForegroundColor Cyan\r\n");
        for probe in report.invariant_defense.epistemic_probe_plans.iter().take(6) {
            out.push_str(&format!(
                "# Probe {} | EIG={:.3} bits | Scope={} | H0={} vs H1={}\r\n",
                probe.probe_id,
                probe.expected_information_gain_bits,
                probe.target_scope,
                probe.ambiguity_hypothesis_a,
                probe.ambiguity_hypothesis_b
            ));
            out.push_str(&format!(
                "try {{ {} }} catch {{}}\r\n",
                probe.read_only_command_or_query
            ));
        }
        out.push_str("\r\n");
    }

    // SHA-256 Chain of Custody
    out.push_str("# Chain-of-Custody SHA-256 Manifest\r\n");
    out.push_str("$Manifest = Join-Path $OutDir 'SHA256_MANIFEST.txt'\r\n");
    out.push_str("Get-ChildItem -Path $OutDir -File -Recurse | Where-Object { $_.Name -ne 'SHA256_MANIFEST.txt' } | ForEach-Object {\r\n");
    out.push_str("    $h = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLower()\r\n");
    out.push_str("    \"$h  $($_.FullName.Substring($OutDir.Length + 1))\"\r\n");
    out.push_str("} | Out-File -FilePath $Manifest -Encoding utf8\r\n\r\n");

    out.push_str("Write-Host \"\" \r\n");
    out.push_str("Write-Host \"[DONE] Triage completed ($($script:FindingsCount) live findings). Output: $OutDir\" -ForegroundColor Green\r\n");
    out.push_str("Write-Host \"       Next: fdai-log-win.exe analyze <original_logs> --extra-input `\"$OutDir`\" --report-xlsx round2_report.xlsx\" -ForegroundColor Cyan\r\n");
    out
}
