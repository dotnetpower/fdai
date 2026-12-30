$keep = "$env:windir\Temp\fdai-software-list"; $text = if (Test-Path $keep) { [IO.File]::ReadAllText($keep) } else { '' }; $from = ($page - 1) * 3600
"FDAI $page $($text.Length) $(if ($from -lt $text.Length) { $text.Substring($from, [Math]::Min(3600, $text.Length - $from)) }) IADF"
if ($from + 3600 -ge $text.Length) { Remove-Item -Force $keep }
