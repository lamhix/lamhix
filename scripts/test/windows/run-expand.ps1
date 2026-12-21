# Snippet keywords typed in another app (`;sig` turns into the snippet), on Windows.
# Starts its own copy of Lamhix with four snippets, builds expand-typing.cs with the C#
# compiler that comes with Windows, and lets it type into its own window. Hands off the
# keyboard and mouse while it runs (about 15 seconds): it clicks into its window.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-expand.ps1
param([string]$Exe = "")
$Root = (Resolve-Path "$PSScriptRoot\..\..\..").Path
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
$work = "$Root\target\expand-test"
New-Item -ItemType Directory -Force $work | Out-Null

$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
& $csc /nologo /target:winexe /r:System.Drawing.dll "/out:$work\expand-typing.exe" "$PSScriptRoot\expand-typing.cs"
if (-not $?) { throw "could not build expand-typing.cs" }

$arabic = [string]::new([char[]](0x645, 0x631, 0x62D, 0x628, 0x627))
# Names nobody has: your own Lamhix is watching the keys too.
$settings = "[snippets]`nzqsig = `"Best,\nSam`"`nzqsignature = `"Sam Lamhix`"`nd = `"date {date}`"`nar = `"$arabic`"`n"
[IO.File]::WriteAllText("$work\settings.toml", $settings, (New-Object Text.UTF8Encoding $false))
$env:LAMHIX_SETTINGS = "$work\settings.toml"
$env:LAMHIX_INSTANCE = 'expandtest'
$lamhix = Start-Process $Exe -ArgumentList '--hidden' -PassThru
Start-Sleep -Seconds 3

$result = "$work\result.txt"
Remove-Item $result -ErrorAction SilentlyContinue
$typing = Start-Process "$work\expand-typing.exe" -ArgumentList "`"$result`"" -PassThru
if (-not $typing.WaitForExit(60000)) { $typing.Kill(); "FAIL timed out" }
Stop-Process -Id $lamhix.Id -ErrorAction SilentlyContinue
$lines = Get-Content $result -Encoding UTF8 -ErrorAction SilentlyContinue
$lines
if (-not ($lines -contains 'fails: 0')) { exit 1 }
