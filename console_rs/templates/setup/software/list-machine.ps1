[Threading.Thread]::CurrentThread.Priority = 'Lowest'; (Get-Process -Id $PID).PriorityClass = 'Idle'
if (-not $disk) {
  $soft = 'HKLM:\SOFTWARE'; $win = $env:windir
  function expand($text) { [Environment]::ExpandEnvironmentVariables($text) }
  function services { Get-CimInstance Win32_Service -Filter "State='Running' OR StartMode='Auto'" }
}
$skip = '^[A-Z]:\\(Windows|\$Recycle\.Bin|System Volume Information|Recovery|WindowsAzure|Packages)(\\|$)|\\dotnet\\sdk(\\|$)|\\\.git$'
$w = Get-ItemProperty "$soft\Microsoft\Windows NT\CurrentVersion"; $major = if ($null -ne $w.CurrentMajorVersionNumber) { "$($w.CurrentMajorVersionNumber).$($w.CurrentMinorVersionNumber)" } else { $w.CurrentVersion }; $build = "$major.$($w.CurrentBuildNumber).$($w.UBR)"
say 'v' 1; say 'os' 'windows' $build "windows/$(if ($(if ($disk) { [IO.Directory]::Exists("$win\SysArm32") } else { $env:PROCESSOR_ARCHITECTURE -eq 'ARM64' })) { 'arm64' } else { 'x64' })" $(if ($disk) { $w.ProductName } else { (Get-CimInstance Win32_OperatingSystem).Caption })
# The builds that the monthly updates of Microsoft raise: Windows, .NET Framework and SQL Server.
say 'win' $(if ($w.InstallationType -like '*Server*') { 'Server' } else { 'Client' }) $build
function newest($folder, $line) { Get-ChildItem "$win\Microsoft.NET\Framework64\$folder\*.dll" | ForEach-Object { $v = $_.VersionInfo; "$($v.FileMajorPart).$($v.FileMinorPart).$($v.FileBuildPart).$($v.FilePrivatePart)" } | Where-Object { $_ -match $line } | Sort-Object { [version]$_ } | Select-Object -Last 1 }
$v = newest 'v4.0.30319' '^4\.[678]\.'; if ($v) { say 'ndp' $v }
if ((Get-ItemProperty "$soft\Microsoft\NET Framework Setup\NDP\v3.5").Install -eq 1) { $v = newest 'v2.0.50727' '^2\.0\.50727\.'; if ($v) { say 'ndp' $v } }
$sql = "$soft\Microsoft\Microsoft SQL Server"; $names = Get-Item "$sql\Instance Names\SQL"
foreach ($n in $names.GetValueNames()) { say 'sql' $n (Get-ItemProperty "$sql\$($names.GetValue($n))\Setup").PatchLevel }
foreach ($p in Get-ItemProperty "$soft\Microsoft\Windows\CurrentVersion\Uninstall\*", "$soft\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*") { if ($p.DisplayName -and $p.SystemComponent -ne 1 -and -not $p.ParentKeyName) { say 'prog' $p.DisplayName $p.DisplayVersion } }
# The folder of each site and application, with the name of the site. A site runs when its pool is started.
$c = New-Object Xml.XmlDocument; $c.Load("$win\System32\inetsrv\config\applicationHost.config"); $roots = @{}
foreach ($s in $c.SelectNodes('//sites/site')) { foreach ($a in $s.SelectNodes('application')) { $p = expand $a.SelectSingleNode("virtualDirectory[@path='/']").physicalPath; if ($p) { $roots[$p] = "IIS $($s.name)$(if ($a.path -ne '/') { $a.path })"; if ($s.GetAttribute('serverAutoStart') -ne 'false') { say 'svc' $roots[$p] "$env:windir\System32\inetsrv\w3wp.exe" "$p\site" } } } }
foreach ($s in services) { $p = if ($s.PathName -match '^"([^"]+)"') { $matches[1] } else { ($s.PathName -split '(?<=\.exe)\s', 2)[0] }; if ($p -and $p -notmatch '\\Windows\\') { $file = if ($s.PathName -match '"?([A-Za-z]:\\[^"]+?\.(dll|jar|js|py))"?(\s|$)') { $matches[1] }; say 'svc' $s.Name $p $file } }
if (-not $disk) { foreach ($p in Get-Process) { foreach ($m in $p.Modules) { if ($m.FileName -match '^(.*\\shared\\Microsoft\.[A-Za-z]+\.App\\[0-9][^\\]*)\\') { say 'use' $p.ProcessName $matches[1] } } } }
foreach ($d in $(if ($disk) { $disk.Keys } else { Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { $_.DeviceID } })) { look "$d\" }
if ($disk) {
  foreach ($k in $disk.Keys) { [void]$out.Replace("$tab$k\", "$tab<$($disk[$k])\") }; [void]$out.Replace("$tab<", $tab)
  if ($left -gt 0) { say 'cut' 'data_disks_unread' $left }
}
say 'end'
$keep = "$env:windir\Temp\fdai-software-list"; Remove-Item -Force $keep
$bytes = [Text.Encoding]::UTF8.GetBytes((($out.ToString() -split "`n" | Select-Object -Unique) -join "`n")); $m = New-Object IO.MemoryStream; $g = New-Object IO.Compression.GZipStream($m, [IO.Compression.CompressionLevel]::Optimal); $g.Write($bytes, 0, $bytes.Length); $g.Close()
[IO.File]::WriteAllText($keep, [Convert]::ToBase64String($m.ToArray()))
