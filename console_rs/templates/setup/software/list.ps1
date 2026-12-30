# FDAI software list. Reads names and versions of installed software and prints them.
# It changes no setting, starts no program of this machine that it looks at, and opens no connection.
$ErrorActionPreference = 'SilentlyContinue'; $tab = [string][char]9; $out = New-Object Text.StringBuilder
function say { [void]$out.Append((($args | ForEach-Object { ([string]$_) -replace '[\x00-\x1f]', '' }) -join $tab) + [char]10) }
# The text that every .NET program in one file holds, in the two-byte writing of Windows.
$bundle = 'BUNDLE_EXTRACT'.ToCharArray() -join [string][char]0
$latin = [Text.Encoding]::GetEncoding(28591)
$list = New-Object Text.RegularExpressions.Regex '\x22([A-Za-z0-9._-]+/[0-9][0-9A-Za-z.+-]*)\x22\s*:\s*\{\s*\x22type\x22\s*:\s*\x22(package|runtimepack)\x22'
function net($f, $text) { $n = 0; foreach ($m in $list.Matches($text)) { say 'net' $f $m.Groups[2].Value $m.Groups[1].Value; $n++ }; $n }
function program($f, $size) {
  if ($size -gt 400MB) { say 'cut' 'program_unread' $f; return }
  $text = $latin.GetString([IO.File]::ReadAllBytes($f))
  if ($text.IndexOf('Go buildinf:', [StringComparison]::Ordinal) -ge 0) {
    $m = [regex]::Match($text, 'go(1\.[0-9]+(\.[0-9]+)?)'); if ($m.Success) { say 'go' $f 'stdlib' $m.Groups[1].Value }
    foreach ($m in [regex]::Matches($text, '(?:dep|=>)\t([^\t\n ]+)\t(v[0-9][^\t\n ]*)')) { say 'go' $f $m.Groups[1].Value $m.Groups[2].Value }
  } elseif ($size -gt 5MB -and $text.IndexOf($bundle, [StringComparison]::Ordinal) -ge 0) { if ((net $f $text) -eq 0) { say 'cut' 'program_unread' $f } }
}
function jar($f) {
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $z = [IO.Compression.ZipFile]::OpenRead($f); if (-not $z) { say 'cut' 'program_unread' $f; return }
  $found = $false
  foreach ($e in $z.Entries) {
    if ($e.FullName -match '^META-INF/maven/.*/pom\.properties$' -and $e.Length -lt 65536) {
      $r = New-Object IO.StreamReader($e.Open()); $p = @{}; foreach ($l in $r.ReadToEnd() -split '\n') { $k, $v = $l.Trim() -split '=', 2; $p[$k] = $v }; $r.Close()
      if ($p.groupId -and $p.artifactId -and $p.version) { say 'jar' $f $p.groupId $p.artifactId $p.version; $found = $true }
    } elseif ($e.FullName -like '*.jar') { say 'jar' ($f + '!/' + $e.FullName) '' $e.Name ''; $found = $true }
  }
  $z.Dispose(); if (-not $found) { say 'jar' $f '' (Split-Path $f -Leaf) '' }
}
function look($root) {
  $todo = New-Object Collections.Generic.Stack[string]; $todo.Push($root)
  while ($todo.Count) {
    $d = $todo.Pop(); $entry = New-Object IO.DirectoryInfo $d
    if ($d -match '\\shared\\Microsoft\.[A-Za-z]+\.App\\[0-9][^\\]*$') { say 'rt' $d; continue }
    try { $files = $entry.GetFiles(); $folders = $entry.GetDirectories() } catch { continue }
    $listed = $false; $dlls = @()
    foreach ($i in $files) {
      $f = $i.FullName; $n = $i.Name
      if ($n -like '*.deps.json') { $listed = $true; [void](net $f ([IO.File]::ReadAllText($f))) }
      elseif ($n -like '*.runtimeconfig.json') { foreach ($m in [regex]::Matches([IO.File]::ReadAllText($f), '\x22name\x22\s*:\s*\x22(Microsoft\.[A-Za-z]+\.App)\x22\s*,\s*\x22version\x22\s*:\s*\x22([^\x22]+)\x22')) { say 'fw' $f $m.Groups[1].Value $m.Groups[2].Value } }
      elseif ($n -eq 'package.json' -and $d -match '\\node_modules\\(@[^\\]+\\)?[^\\]+$') { $p = [IO.File]::ReadAllText($f) | ConvertFrom-Json; if ($p.name -and $p.version) { say 'npm' $f $p.name $p.version } }
      elseif (($n -eq 'METADATA' -and $d -like '*.dist-info') -or ($n -eq 'PKG-INFO' -and $d -like '*.egg-info')) { $p = @{}; foreach ($l in [IO.File]::ReadAllLines($f)) { if ($l -eq '') { break }; if ($l -match '^(Name|Version): (.+)$') { $p[$matches[1]] = $matches[2] } }; say 'py' $f $p.Name $p.Version }
      elseif ($n -match '\.[jw]ar$') { jar $f }
      elseif ($n -like '*.dll') { $dlls += $f }
      elseif ($n -like '*.exe' -and $i.Length -gt 900KB) { program $f $i.Length }
    }
    # An application for .NET Framework has no list, so its libraries name themselves.
    if (-not $listed -and $d -match '\\bin$') { foreach ($f in $dlls) { $v = [Diagnostics.FileVersionInfo]::GetVersionInfo($f); if ($v.ProductVersion -match '^\d+\.\d+\.\d+') { say 'dll' $f ([IO.Path]::GetFileNameWithoutExtension($f)) ($v.ProductVersion -replace '^(\d+\.\d+\.\d+)\.\d+$', '$1') } } }
    foreach ($i in $folders) { if (-not ($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -and $i.FullName -notmatch $skip) { $todo.Push($i.FullName) } }
  }
}
