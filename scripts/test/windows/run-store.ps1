param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "store"
$notes = "$Root\target\extensions\notes"
Open-Lamhix "store notes" "{ENTER}"; Start-Sleep 1
Result "install" (Test-Path "$notes\icon.svg") "Notes is in the extensions folder"
Open-Lamhix "note from the test" ""; Start-Sleep 1.5
Send-LamhixKeys "{ENTER}"; Start-Sleep 1
Save-LamhixWindow "$Out\store-note.png"
$kept = (Test-Path "$notes\storage.json") -and ([IO.File]::ReadAllText("$notes\storage.json") -match "from the test")
Result "use" $kept "a note was written down"
Open-Lamhix "store notes" "^k{DOWN}{ENTER}"; Start-Sleep 1
Result "remove" (-not (Test-Path "$notes\extension.toml") -and (Test-Path "$notes\storage.json")) "it is gone and what it saved stayed"
Hide-Lamhix
& $Exe "lamhix://store/weather"; Start-Sleep 1.5
$asked = Get-Rows "store weather"
Result "link" ($asked -and -not (Test-Path "$Root\target\extensions\weather")) "it shows Weather and installs nothing"
Stop-Part
