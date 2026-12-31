param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "expand"
$typing = "$Root\target\expand-typing.exe"; $typed = "$Out\expand.txt"
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /r:System.Drawing.dll "/out:$typing" "$PSScriptRoot\expand-typing.cs"
if (-not $?) { throw "could not build expand-typing.cs" }
$arabic = [string]::new([char[]](0x645, 0x631, 0x62D, 0x628, 0x627))
Save-Settings "hotkey = `"Ctrl+Alt+Shift+F11`"`n[snippets]`nzqsig = `"Best,\nSam`"`nzqsignature = `"Sam Lamhix`"`nd = `"date {date}`"`nar = `"$arabic`"`n"
Open-Lamhix "" ""; Hide-Lamhix; Start-Sleep -Milliseconds 500
if (Test-Path $typed) { Remove-Item $typed }
$run = Start-Process $typing -ArgumentList "`"$typed`"" -PassThru
if (-not $run.WaitForExit(60000)) { $run.Kill() }
$lines = @(Get-Content $typed -Encoding UTF8 -ErrorAction SilentlyContinue)
foreach ($line in $lines) { if ($line -match "^(ok|FAIL)\s+(.*?)\s+->\s+(.*)") { Result $Matches[2] ($Matches[1] -eq "ok") $Matches[3] } }
if ($lines -notcontains "fails: 0") { Result "typed to the end" ($lines.Count -gt 10) "$lines" }
Stop-Part
