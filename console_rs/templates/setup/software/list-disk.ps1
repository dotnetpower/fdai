# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# The same list from the copied disks of another machine. They are attached to this one, which is deleted afterwards.
# Nothing on them is started. The registry is opened from a copy of its files.
$disk = @{}; $letters = [Collections.Generic.Queue[string]]('KLMNOPQRSTUVWXYZ'.ToCharArray() | ForEach-Object { "${_}:" }); $parts = @(); $source = ''; $locked = $false
foreach ($d in Get-Disk | Where-Object { -not $_.IsBoot -and -not $_.IsSystem }) {
  Set-Disk -Number $d.Number -IsReadOnly $true; Set-Disk -Number $d.Number -IsOffline $false
  # Windows opens no second disk with the same identity, and a new one has to be written to this copy.
  if ((Get-Disk -Number $d.Number).IsOffline) { Set-Disk -Number $d.Number -IsReadOnly $false; Set-Disk -Number $d.Number -IsOffline $false; Set-Disk -Number $d.Number -IsReadOnly $true }
  $opened = $false
  foreach ($p in Get-Partition -DiskNumber $d.Number | Where-Object { $_.Size -gt 60MB -and $_.Type -ne 'Reserved' -and $_.Type -ne 'System' -and $_.Type -ne 'Recovery' }) {
    $at = $letters.Dequeue()
    if ([string]$p.DriveLetter -match '[A-Z]') { $at = "$($p.DriveLetter):" } else { Add-PartitionAccessPath -DiskNumber $d.Number -PartitionNumber $p.PartitionNumber -AccessPath "$at\" }
    if (-not [IO.Directory]::Exists("$at\") -or -not (Get-Volume -DriveLetter $at[0]).FileSystem) { if ($p.Size -gt 5GB) { $locked = $true }; continue }
    $opened = $true; $parts += @{ at = $at; id = $(if ($d.PartitionStyle -eq 'GPT') { [string]$p.Guid } else { "$($d.Signature)/$($p.Offset)" }) }
    if (-not $source -and [IO.File]::Exists("$at\Windows\System32\config\SOFTWARE")) { $source = $at }
  }
  if (-not $opened) { $left++ }
}
if (-not $source) { if ($locked) { 'FDAI locked IADF' }; exit }
$win = "$source\Windows"; $hives = "$env:windir\Temp\fdai-hives"; [void][IO.Directory]::CreateDirectory($hives)
Get-ChildItem "$win\System32\config" -Force | Where-Object { $_.Name -match '^(SOFTWARE|SYSTEM)(\.LOG\d?)?$' } | ForEach-Object { [IO.File]::Copy($_.FullName, "$hives\$($_.Name)", $true); [IO.File]::SetAttributes("$hives\$($_.Name)", 'Normal') }
[void](reg load HKLM\fdai-software "$hives\SOFTWARE" 2>&1); [void](reg load HKLM\fdai-system "$hives\SYSTEM" 2>&1)
$soft = 'HKLM:\fdai-software'
# The letters that the machine gave to its disks.
$known = @{}; $m = Get-Item 'HKLM:\fdai-system\MountedDevices'
foreach ($n in $m.GetValueNames() -match '^\\DosDevices\\[A-Z]:$') {
  [byte[]]$b = $m.GetValue($n)
  $known[$(if ($b.Length -eq 24) { ([guid][byte[]]$b[8..23]).ToString('B') } elseif ($b.Length -eq 12) { "$([BitConverter]::ToUInt32($b, 0))/$([BitConverter]::ToUInt64($b, 4))" } else { $n })] = $n.Substring(12)
}
foreach ($p in $parts) { $disk[$p.at] = if ($p.at -eq $source) { 'C:' } elseif ($known[$p.id]) { $known[$p.id] } else { $p.at } }
function expand($text) { $text -replace '(?i)%SystemDrive%', 'C:' -replace '(?i)%(SystemRoot|windir)%', 'C:\Windows' -replace '(?i)%ProgramFiles%', 'C:\Program Files' }
# What starts with the machine, because nothing runs on a copied disk.
function services {
  $set = 'ControlSet{0:d3}' -f (Get-ItemProperty 'HKLM:\fdai-system\Select').Current
  foreach ($s in Get-ChildItem "HKLM:\fdai-system\$set\Services") { if ($s.GetValue('Start') -eq 2 -and ($s.GetValue('Type') -band 0x30)) { [pscustomobject]@{ Name = $s.PSChildName; PathName = expand ([string]$s.GetValue('ImagePath', '', 'DoNotExpandEnvironmentNames')) } } }
}
