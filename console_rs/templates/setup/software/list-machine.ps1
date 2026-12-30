[Threading.Thread]::CurrentThread.Priority = 'Lowest'; (Get-Process -Id $PID).PriorityClass = 'Idle'
$skip = '^[A-Z]:\\(Windows|\$Recycle\.Bin|System Volume Information|Recovery|WindowsAzure|Packages)(\\|$)|\\dotnet\\sdk(\\|$)|\\\.git$'
$w = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'; $build = "$($w.CurrentMajorVersionNumber).$($w.CurrentMinorVersionNumber).$($w.CurrentBuildNumber).$($w.UBR)"
say 'v' 1; say 'os' 'windows' $build "windows/$(if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' })" (Get-CimInstance Win32_OperatingSystem).Caption
say 'cut' 'windows_updates' $build
# The folder of each site and application, with the name of the site. A site runs when its pool is started.
$c = New-Object Xml.XmlDocument; $c.Load("$env:windir\System32\inetsrv\config\applicationHost.config"); $roots = @{}
foreach ($s in $c.SelectNodes('//sites/site')) { foreach ($a in $s.SelectNodes('application')) { $p = [Environment]::ExpandEnvironmentVariables($a.SelectSingleNode("virtualDirectory[@path='/']").physicalPath); if ($p) { $roots[$p] = "IIS $($s.name)$(if ($a.path -ne '/') { $a.path })"; if ($s.GetAttribute('serverAutoStart') -ne 'false') { say 'svc' $roots[$p] "$env:windir\System32\inetsrv\w3wp.exe" "$p\site" } } } }
foreach ($s in Get-CimInstance Win32_Service -Filter "State='Running' OR StartMode='Auto'") { $p = if ($s.PathName -match '^"([^"]+)"') { $matches[1] } else { ($s.PathName -split '(?<=\.exe)\s', 2)[0] }; if ($p -and $p -notmatch '\\Windows\\') { $file = if ($s.PathName -match '"?([A-Za-z]:\\[^"]+?\.(dll|jar|js|py))"?(\s|$)') { $matches[1] }; say 'svc' $s.Name $p $file } }
foreach ($p in Get-Process) { foreach ($m in $p.Modules) { if ($m.FileName -match '^(.*\\shared\\Microsoft\.[A-Za-z]+\.App\\[0-9][^\\]*)\\') { say 'use' $p.ProcessName $matches[1] } } }
foreach ($d in Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3') { look "$($d.DeviceID)\" }
say 'end'
$keep = "$env:windir\Temp\fdai-software-list"; Remove-Item -Force $keep
$bytes = [Text.Encoding]::UTF8.GetBytes((($out.ToString() -split "`n" | Select-Object -Unique) -join "`n")); $m = New-Object IO.MemoryStream; $g = New-Object IO.Compression.GZipStream($m, [IO.Compression.CompressionLevel]::Optimal); $g.Write($bytes, 0, $bytes.Length); $g.Close()
[IO.File]::WriteAllText($keep, [Convert]::ToBase64String($m.ToArray()))
