// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The one fixed set of commands that looks inside a virtual machine. A model only names the machine and a
//! service. The commands read and change nothing, and the person sees them before they agree.

/// The right that Azure asks for. It could also change the machine, so FDAI never holds it.
pub const ACTION: &str = "Microsoft.Compute/virtualMachines/runCommand/action";
/// Azure keeps only the last 4096 bytes of the output, so every part is cut short.
const LINUX: &str = r#"export LC_ALL=C
q() { timeout 8 "$@" 2>/dev/null; }
echo "== up"; q uptime
echo "== memory MB"; q free -m
echo "== disks by use: type, size KB, used KB, free KB, used %"; q df -PT -x tmpfs -x devtmpfs -x overlay -x squashfs | tail -n +2 | sort -k6 -rn | head -6
echo "== inodes over 80%"; q df -Pi -x tmpfs -x devtmpfs -x overlay -x squashfs | awk 'NR>1 && $5+0>80 {print $6, $5}' | head -4
echo "== disks that became read-only"; awk '$3 ~ /^(ext|xfs|btrfs)/ && $4 ~ /^ro(,|$)/ {print $2}' /proc/mounts | head -4
echo "== failed services"; q systemctl --failed --no-legend --plain | cut -c1-110 | head -6
echo "== most CPU: name, pid, CPU %, memory %"; q ps -eo comm,pid,pcpu,pmem --sort=-pcpu | sed -n 2,5p
echo "== most memory: name, pid, memory %, KB"; q ps -eo comm,pid,pmem,rss --sort=-rss | sed -n 2,5p
echo "== open ports"; q ss -lntH | awk '{print $4}' | sort -u | head -14 | tr '\n' ' '; echo
echo "== killed for memory, 24 hours"; q journalctl -k --since -24h -o short-iso --no-pager | grep -iE 'out of memory|oom-kill' | tail -2 | cut -c1-160
echo "== errors, 1 hour"; q journalctl -p err --since -1h -o short-iso --no-pager | tail -6 | cut -c1-180
"#;
const LINUX_SERVICE: &str = r#"echo "== service NAME"; q systemctl show 'NAME' -p LoadState,ActiveState,SubState,Result,ExecMainStatus,NRestarts,ActiveEnterTimestamp,UnitFileState | tr '\n' ' '; echo
q journalctl -u 'NAME' -n 8 -o short-iso --no-pager | cut -c1-200
"#;
const WINDOWS: &str = r#"$ErrorActionPreference='SilentlyContinue'; $ProgressPreference='SilentlyContinue'
$o=Get-CimInstance Win32_OperatingSystem
"== up"; "since $($o.LastBootUpTime.ToUniversalTime().ToString('s'))Z, $($o.Caption)"
"== memory MB"; "total $([int]($o.TotalVisibleMemorySize/1KB)), free $([int]($o.FreePhysicalMemory/1KB))"
"== CPU now"; "$((Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average)%"
"== disks"; Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { "$($_.DeviceID) $([int]($_.FreeSpace/1GB)) GB free of $([int]($_.Size/1GB)) GB" }
"== automatic services that do not run"; Get-CimInstance Win32_Service -Filter "StartMode='Auto' AND State<>'Running' AND ExitCode<>0" | Select-Object -First 8 | ForEach-Object { "$($_.Name), exit code $($_.ExitCode)" }
"== most CPU seconds"; Get-Process | Sort-Object CPU -Descending | Select-Object -First 4 | ForEach-Object { "$($_.Name) $([int]$_.CPU)" }
"== most memory MB"; Get-Process | Sort-Object WS -Descending | Select-Object -First 4 | ForEach-Object { "$($_.Name) $([int]($_.WS/1MB))" }
"== open ports"; (Get-NetTCPConnection -State Listen | Select-Object -ExpandProperty LocalPort -Unique | Sort-Object | Select-Object -First 20) -join ' '
"== errors, 1 hour"; Get-WinEvent -FilterHashtable @{LogName='System','Application'; Level=1,2; StartTime=(Get-Date).AddHours(-1)} -MaxEvents 6 | ForEach-Object { $m=($_.Message -replace '\s+',' '); "$($_.TimeCreated.ToUniversalTime().ToString('s'))Z $($_.ProviderName) $($_.Id): $($m.Substring(0,[Math]::Min(150,$m.Length)))" }
"#;
const WINDOWS_SERVICE: &str = r#""== service NAME"; Get-CimInstance Win32_Service -Filter "Name='NAME'" | ForEach-Object { "$($_.Name) $($_.State), starts $($_.StartMode), exit code $($_.ExitCode)" }
Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Service Control Manager'; StartTime=(Get-Date).AddDays(-1)} | Where-Object { $_.Message -like '*NAME*' } | Select-Object -First 5 | ForEach-Object { "$($_.TimeCreated.ToUniversalTime().ToString('s'))Z $($_.Id): $(($_.Message -replace '\s+',' '))" }
"#;

/// A name that is safe between quotes in both shells and is no option.
#[must_use]
pub fn is_service(name: &str) -> bool {
    (1..=80).contains(&name.len()) && !name.starts_with('-') && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.@".contains(c))
}

/// The commands as they run. `service` stands last, because Azure cuts off the beginning of a long output.
#[must_use]
pub fn commands(windows: bool, service: &str) -> String {
    let (all, one) = if windows { (WINDOWS, WINDOWS_SERVICE) } else { (LINUX, LINUX_SERVICE) };
    if is_service(service) { format!("{all}{}", one.replace("NAME", service)) } else { String::from(all) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_name_joins_the_commands() {
        for bad in ["", "-h", "a'; reboot", "a b", "$(id)", "a\nb", "a\"b"] {
            assert!(!is_service(bad), "{bad}");
            assert_eq!(commands(false, bad), LINUX);
        }
        assert!(commands(false, "nginx.service").contains("journalctl -u 'nginx.service' -n 8") && commands(true, "W3SVC").contains("Name='W3SVC'"));
    }

    #[test]
    fn the_commands_change_nothing() {
        for text in [commands(false, "a"), commands(true, "a")] {
            let low = text.replace("2>/dev/null", "").to_lowercase();
            for word in ["rm ", "systemctl restart", "systemctl start", "systemctl stop", "set-", "remove-", "restart-", "stop-", "start-", "new-", "> ", ">>", "tee ", "curl", "wget", "invoke-", "kill "] {
                assert!(!low.contains(word), "{word}");
            }
        }
    }
}
