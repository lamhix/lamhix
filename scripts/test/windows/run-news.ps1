# What's new, the first time Lamhix opens after an update, with the lines of CHANGELOG.md from
# a stand-in for GitHub (scripts\test\release.py, needs Python). Once it is read, the next
# start doesn't show it. Presses a key only while the test copy is in front (about 20 seconds).
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-news.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$port = 18767
$env:LAMHIX_INSTANCE = "test-news"
$env:LAMHIX_WELCOME = "1"
$env:LAMHIX_UPDATE_API = "http://127.0.0.1:$port"
$data = "$env:APPDATA\lamhix-test-news"
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $data | Out-Null
[IO.File]::WriteAllText("$data\welcome.json", '{"tour": true, "version": "0.1.0"}')

$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
$log = "$Out\lamhix-news.log"
$again = "$Out\lamhix-news-again.log"
$server = Start-Process (Get-Command python).Source -PassThru -WindowStyle Hidden -ArgumentList "`"$Root\scripts\test\release.py`" $port"

Start-Lamhix $Exe $log
& $Exe show
Start-Sleep -Seconds 1
Save-LamhixWindow "$Out\news.png"
Result "after an update" (Select-String -Path $log -Pattern "what's new in .*: [1-9]\d* notes" -Quiet) "news.png shows what is new"
Send-LamhixKeys "{ENTER}"
Result "read" (Select-String -Path $log -Pattern "what's new in .* read" -Quiet) "Enter closes it"
& $Exe hide

Start-Lamhix $Exe $again
Result "not again" (Select-String -Path $again -Pattern "welcome: Nothing" -Quiet) "the next start doesn't show it"

Get-TestLamhix | Stop-Process -Force
Stop-Process -Id $server.Id -Force
Start-Sleep -Milliseconds 500
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
if ($script:fails) { exit 1 }
