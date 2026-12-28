# Taking back what was changed last: a clip that was deleted, the whole history once it was
# cleared, a snippet, a timer, and the list of it all. Text that was replaced is in run-ai.ps1,
# and a window that was moved in run-windows.ps1. Half a minute.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-undo.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix-undo.log"
# Written empty instead of deleted (see run-clipboard.ps1).
$data = "$env:APPDATA\lamhix-test"
New-Item -ItemType Directory -Force $data | Out-Null
[IO.File]::WriteAllText("$data\clipboard.json", "[]")
[IO.File]::WriteAllText("$data\frecency.json", "{}")
$copiedBefore = [System.Windows.Forms.Clipboard]::GetText()
Start-Lamhix $Exe $log
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Get-Rows([string]$Query) {
    $line = Get-Content $log -Encoding UTF8 | Where-Object { $_.Contains("results for `"$Query`": ") } | Select-Object -Last 1
    "$line" -replace '^.*?": ', ''
}
function Get-Undone { (Get-Content $log -Encoding UTF8 | Select-String "undone: .*" | Select-Object -Last 1).Matches.Value }
function Copy-Text([string]$Text) { [System.Windows.Forms.Clipboard]::SetText($Text); Start-Sleep -Milliseconds 900 }
$open = [char]0x201C; $close = [char]0x201D

Send-Lamhix $Exe "undo " ""; Start-Sleep -Milliseconds 400
Result "nothing yet" ((Get-Rows "undo ").StartsWith("Nothing to undo")) (Get-Rows "undo ")
& $Exe hide
Copy-Text "a first thing"; Copy-Text "a second thing"; Copy-Text "a third thing"
$all = "a third thing | a second thing | a first thing"
# The last of the actions deletes the row.
Send-Lamhix $Exe "clip " "{DOWN}^k{UP}{ENTER}"; Start-Sleep -Milliseconds 500
Result "delete a clip" ((Get-Rows "clip ") -eq "a third thing | a first thing") (Get-Rows "clip ")
Save-LamhixWindow "$Out\undo-deleted.png"
Send-LamhixKeys "^z"; Start-Sleep -Milliseconds 500
Result "Ctrl+Z" ((Get-Rows "clip ") -eq $all) (Get-Undone)
Send-Lamhix $Exe "clear clipboard" "{ENTER}{ENTER}"; Start-Sleep -Milliseconds 600; & $Exe hide
Send-Lamhix $Exe "clip " ""; Start-Sleep -Milliseconds 400
Result "clear them" (-not (Get-Rows "clip ").Contains("thing")) (Get-Rows "clip ")
& $Exe hide
Send-Lamhix $Exe "undo last" "{ENTER}"; Start-Sleep -Milliseconds 800
Send-Lamhix $Exe "clip " ""; Start-Sleep -Milliseconds 400
Result "undo last change" ((Get-Rows "clip ") -eq $all) (Get-Undone)
& $Exe hide

# A snippet, in the settings: four sections right, past its option to Add, name, text.
function Test-Snippet { [bool](Select-String -Path $script:TestSettings -Pattern "^tst = " -Quiet) }
Send-Lamhix $Exe "" "^,{RIGHT 4}{DOWN}{ENTER}"; Start-Sleep -Milliseconds 400
Send-LamhixKeys "tst{TAB}Hello{ENTER}"; Start-Sleep -Milliseconds 700
Result "add a snippet" (Test-Snippet) ""
Send-LamhixKeys "^z"; Start-Sleep -Milliseconds 500; Save-LamhixWindow "$Out\undo-settings.png"
Result "in the settings" (-not (Test-Snippet) -and "$(Get-Undone)".EndsWith("Added the snippet ${open}tst$close")) (Get-Undone)
& $Exe hide

# A timer that was cancelled goes on.
Send-Lamhix $Exe "timer 20m tea" "{ENTER}"; Start-Sleep -Milliseconds 400; & $Exe hide
Send-Lamhix $Exe "timer" "{ENTER}"; Start-Sleep -Milliseconds 400; & $Exe hide
Send-Lamhix $Exe "undo " ""; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\undo-list.png"
Result "the list" ((Get-Rows "undo ").StartsWith("Cancelled the timer ${open}tea$close")) (Get-Rows "undo ")
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
Result "from the list" ("$(Get-Undone)".EndsWith("timer ${open}tea$close")) (Get-Undone)

& $Exe hide
if ($copiedBefore) { [System.Windows.Forms.Clipboard]::SetText($copiedBefore) } else { [System.Windows.Forms.Clipboard]::Clear() }
Get-TestLamhix | Stop-Process -Force
if ($script:fails) { "$($script:fails) failed"; exit 1 }
"All passed"
