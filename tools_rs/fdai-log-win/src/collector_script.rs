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
    let want_security = want_all
        || gap_ids.contains("GAP-REQ-LATERAL-TARGET")
        || gap_ids.contains("GAP-REQ-WEB-TO-HOST")
        || gap_ids.contains("GAP-REQ-WINDOWS-SECURITY")
        || gap_ids.contains("GAP-REQ-DB-HOST-CORR")
        || gap_ids.contains("GAP-REQ-ANTIFORENSICS");
    let want_ad = want_all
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

    out.push_str("$ErrorActionPreference = 'Continue'\r\n");
    out.push_str("$HostName = $env:COMPUTERNAME\r\n");
    out.push_str("$Stamp = Get-Date -Format 'yyyyMMdd_HHmmss'\r\n");
    out.push_str("$BaseDir = if ($PSScriptRoot) { $PSScriptRoot } else { (Get-Location).Path }\r\n");
    out.push_str("$OutDir = Join-Path $BaseDir \"fdai_extra_logs_${HostName}_${Stamp}\"\r\n");
    out.push_str("New-Item -ItemType Directory -Path $OutDir -Force | Out-Null\r\n");
    out.push_str("Write-Host \"[FDAI Collector] Output folder: $OutDir\" -ForegroundColor Cyan\r\n\r\n");

    out.push_str("function Export-EvtxSafe([string]$Channel, [string]$FileName) {\r\n");
    out.push_str("    $dest = Join-Path $OutDir $FileName\r\n");
    out.push_str("    try {\r\n");
    out.push_str("        $null = wevtutil gl \"$Channel\" 2>$null\r\n");
    out.push_str("        if ($LASTEXITCODE -eq 0) {\r\n");
    out.push_str("            wevtutil epl \"$Channel\" \"$dest\" /ow:true 2>$null\r\n");
    out.push_str("            if (Test-Path $dest) { Write-Host \"  [OK] $Channel -> $FileName\" -ForegroundColor Green }\r\n");
    out.push_str("        }\r\n");
    out.push_str("    } catch {\r\n");
    out.push_str("        Write-Host \"  [SKIP] $Channel ($($_.Exception.Message))\" -ForegroundColor Yellow\r\n");
    out.push_str("    }\r\n");
    out.push_str("}\r\n\r\n");

    out.push_str("function Copy-DirSafe([string]$Src, [string]$SubName, [int]$MaxDays = 30) {\r\n");
    out.push_str("    if (-not (Test-Path $Src)) { return }\r\n");
    out.push_str("    $dest = Join-Path $OutDir $SubName\r\n");
    out.push_str("    New-Item -ItemType Directory -Path $dest -Force | Out-Null\r\n");
    out.push_str("    $cutoff = (Get-Date).AddDays(-$MaxDays)\r\n");
    out.push_str("    Get-ChildItem -Path $Src -File -Recurse -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -ge $cutoff } | ForEach-Object {\r\n");
    out.push_str("        try {\r\n");
    out.push_str("            $rel = $_.FullName.Substring($Src.Length).TrimStart('\\','/')\r\n");
    out.push_str("            $target = Join-Path $dest $rel\r\n");
    out.push_str("            $parent = Split-Path $target -Parent\r\n");
    out.push_str("            if (-not (Test-Path $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }\r\n");
    out.push_str("            Copy-Item -LiteralPath $_.FullName -Destination $target -Force -ErrorAction SilentlyContinue\r\n");
    out.push_str("        } catch {}\r\n");
    out.push_str("    }\r\n");
    out.push_str("    Write-Host \"  [OK] Copied $Src -> $SubName\" -ForegroundColor Green\r\n");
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
            ("Microsoft-Windows-WinRM/Operational", "WinRM_Operational.evtx"),
            ("Microsoft-Windows-WMI-Activity/Operational", "WMI_Activity_Operational.evtx"),
            ("Microsoft-Windows-TaskScheduler/Operational", "TaskScheduler_Operational.evtx"),
            ("Microsoft-Windows-Windows Defender/Operational", "Defender_Operational.evtx"),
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

    out.push_str("# 6) Lightweight Point-in-Time Triage Snapshots (read-only)\r\n");
    out.push_str("try { w32tm /query /status | Out-File -FilePath (Join-Path $OutDir 'clock_status.txt') -Encoding utf8 } catch {}\r\n");
    out.push_str("try { netstat -ano | Out-File -FilePath (Join-Path $OutDir 'netstat_ano.txt') -Encoding utf8 } catch {}\r\n");
    out.push_str("try { schtasks /query /v /fo csv | Out-File -FilePath (Join-Path $OutDir 'schtasks_v.csv') -Encoding utf8 } catch {}\r\n\r\n");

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
