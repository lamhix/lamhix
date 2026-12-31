param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "undo"
$copiedBefore = $Clip::GetText()
function Get-Undone { Get-Last "undone: " }
function Copy-Text([string]$Text) { $Clip::SetText($Text); Start-Sleep -Milliseconds 900 }
$open = [char]0x201C; $close = [char]0x201D

Open-Lamhix "undo " ""; Start-Sleep -Milliseconds 400
Result "nothing yet" ((Get-Rows "undo ").StartsWith("Nothing to undo")) (Get-Rows "undo ")
Hide-Lamhix
Copy-Text "a first thing"; Copy-Text "a second thing"; Copy-Text "a third thing"
$all = "a third thing | a second thing | a first thing"
Open-Lamhix "clip " "{DOWN}^k{UP}{ENTER}"; Start-Sleep -Milliseconds 500
Result "delete a clip" ((Get-Rows "clip ").StartsWith("a third thing | a first thing")) (Get-Rows "clip ")
Save-LamhixWindow "$Out\undo-deleted.png"
Send-LamhixKeys "^z"; Start-Sleep -Milliseconds 500
Result "Ctrl+Z" ((Get-Rows "clip ").StartsWith($all)) (Get-Undone)
Open-Lamhix "clear clipboard" "{ENTER}{ENTER}"; Start-Sleep -Milliseconds 600; Hide-Lamhix
Open-Lamhix "clip " ""; Start-Sleep -Milliseconds 400
Result "clear them" (-not (Get-Rows "clip ").Contains("thing")) (Get-Rows "clip ")
Hide-Lamhix
Open-Lamhix "undo last" "{ENTER}"; Start-Sleep -Milliseconds 800
Open-Lamhix "clip " ""; Start-Sleep -Milliseconds 400
Result "undo last change" ((Get-Rows "clip ").StartsWith($all)) (Get-Undone)
Hide-Lamhix

function Test-Snippet { [bool](Select-String -Path $script:TestSettings -Pattern "^tst = " -Quiet) }
Open-Setting "add a snippet"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400
Send-LamhixKeys "tst{TAB}Hello{ENTER}"; Start-Sleep -Milliseconds 700
Result "add a snippet" (Test-Snippet) ""
Send-LamhixKeys "^z"; Start-Sleep -Milliseconds 500; Save-LamhixWindow "$Out\undo-settings.png"
Result "in the settings" (-not (Test-Snippet) -and "$(Get-Undone)".EndsWith("Added the snippet ${open}tst$close")) (Get-Undone)
Hide-Lamhix

Open-Lamhix "timer 20m tea" "{ENTER}"; Start-Sleep -Milliseconds 400; Hide-Lamhix
Open-Lamhix "timer" "{ENTER}"; Start-Sleep -Milliseconds 400; Hide-Lamhix
Open-Lamhix "undo " ""; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\undo-list.png"
Result "the list" ((Get-Rows "undo ").StartsWith("Cancelled the timer ${open}tea$close")) (Get-Rows "undo ")
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
Result "from the list" ("$(Get-Undone)".EndsWith("timer ${open}tea$close")) (Get-Undone)

if ($copiedBefore) { $Clip::SetText($copiedBefore) }
Stop-Part
