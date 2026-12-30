$ErrorActionPreference = 'SilentlyContinue'; $ProgressPreference = 'SilentlyContinue'; $skip = '\\dotnet\\sdk(\\|$)|\\\.git$'
say 'v' 1; say 'os' '' '' 'windows/x64' ''
foreach ($d in ($env:HOME + '\site\wwwroot'), 'C:\Program Files\dotnet\shared', 'C:\Program Files (x86)\dotnet\shared') { look $d }
say 'end'
$bytes = [Text.Encoding]::UTF8.GetBytes((($out.ToString() -split '\n' | Select-Object -Unique) -join [string][char]10)); $m = New-Object IO.MemoryStream; $g = New-Object IO.Compression.GZipStream($m, [IO.Compression.CompressionLevel]::Optimal); $g.Write($bytes, 0, $bytes.Length); $g.Close()
[Console]::Out.Write([Convert]::ToBase64String($m.ToArray()))
