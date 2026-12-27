# Asking the AI, on Windows: a question and one more, copying the answer, a command on
# selected text, several conversations, and Claude Code. Those who answer are made up (scripts\test\ai.py), so it
# needs no account and sends nothing; it needs Python. Hands off the keyboard while it runs
# (about a minute): it types into a window of its own and into the test copy, never
# anywhere else.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-ai.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force "$Out\ai-bin" | Out-Null
$log = "$Out\lamhix-ai.log"
$asked = "$Out\ai-asked.jsonl"
$state = "$Out\ai-form.txt"
$chats = "$env:APPDATA\lamhix-test\chats.json"
Remove-Item $asked, $state, $chats -ErrorAction SilentlyContinue
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Read-Log { (Get-Content $log -Encoding UTF8 -ErrorAction SilentlyContinue) -join "`n" }
function Count-Answers { [regex]::Matches((Read-Log), "the AI answered: ").Count }
function Wait-Answer([int]$Count) {
    for ($i = 0; $i -lt 50 -and (Count-Answers) -lt $Count; $i++) { Start-Sleep -Milliseconds 200 }
    Start-Sleep -Milliseconds 500
}
function Set-Answers([string]$Who) {
    $rest = Get-Content $script:TestSettings -Encoding UTF8 | Where-Object { $_ -notmatch "^ai = " }
    [IO.File]::WriteAllLines($script:TestSettings, [string[]](@("ai = `"$Who`"") + $rest), (New-Object Text.UTF8Encoding $false))
    # The settings are read when Lamhix opens.
    & $Exe hide
}

$copiedBefore = [System.Windows.Forms.Clipboard]::GetText()
$fake = "$Root\scripts\test\ai.py"
$python = (Get-Command python).Source
$port = 18766
$server = Start-Process $python -PassThru -WindowStyle Hidden -ArgumentList "`"$fake`" serve $port `"$asked`""
# The stand-in for Claude Code is found first.
[IO.File]::WriteAllText("$Out\ai-bin\claude.cmd", "@`"$python`" `"$fake`" claude `"$asked`" %*`r`n")
$env:OLLAMA_HOST = "127.0.0.1:$port"
$env:PATH = "$Out\ai-bin;$env:PATH"
Start-Lamhix $Exe $log

Set-Answers "ollama"
Send-Lamhix $Exe "ai why is the sky blue" "{ENTER}"
Wait-Answer 1; Save-LamhixWindow "$Out\ai-answer.png"
Result "a question" ((Count-Answers) -eq 1) "asked and answered"
Send-LamhixKeys "and at night"; Send-LamhixKeys "{ENTER}"
Wait-Answer 2; Save-LamhixWindow "$Out\ai-more.png"
Result "one more" ((Read-Log).Contains("the AI answered: That was question 2")) "with what was said before"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 600
$got = [System.Windows.Forms.Clipboard]::GetText()
Result "copy the answer" ($got -eq "That was question 2.") "the clipboard has: $got"

# Another conversation, and between the two in the list on the left.
Send-Lamhix $Exe "ai " "{DOWN}{ENTER}"; Start-Sleep -Milliseconds 600
Send-LamhixKeys "^n"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-new.png"
Send-LamhixKeys "name three planets"; Send-LamhixKeys "{ENTER}"
Wait-Answer 3; Save-LamhixWindow "$Out\ai-chats.png"
$last = Get-Content $asked -Tail 1
Result "a new chat" ($last.Contains("name three planets") -and -not $last.Contains("and at night")) "it knows nothing of the other"
Send-LamhixKeys "{TAB}"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-other.png"
Send-LamhixKeys "and in winter"; Send-LamhixKeys "{ENTER}"
Wait-Answer 4; Start-Sleep -Milliseconds 500
Result "the other chat" ((Get-Content $asked -Tail 1).Contains("and at night")) "Tab goes to it, and it goes on"
$kept = Get-Content $chats -Raw -Encoding UTF8
Result "kept" ($kept.Contains("and in winter") -and $kept.Contains("name three planets")) "both are on the disk"
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP}{ENTER}"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-delete.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 700
$kept = Get-Content $chats -Raw -Encoding UTF8
Result "delete a chat" (-not $kept.Contains("and in winter") -and $kept.Contains("name three planets")) "one is gone, the other stays"

# A command on the text selected in another window, and the answer in its place.
[System.Windows.Forms.Clipboard]::SetText("copied before")
$form = Start-Process powershell -PassThru -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\testform.ps1`" -Out `"$state`""
for ($i = 0; $i -lt 20 -and -not (Test-Path $state); $i++) { Start-Sleep -Milliseconds 500 }
$handle = (Get-Process -Id $form.Id).MainWindowHandle
[LamhixTestWin]::SetForegroundWindow($handle) | Out-Null; Start-Sleep -Milliseconds 400
if ([LamhixTestWin]::GetForegroundWindow() -ne $handle) {
    Result "the selected text" $false "the test window is not in front; no key was pressed"
} else {
    [System.Windows.Forms.SendKeys]::SendWait("teh sky is blue"); Start-Sleep -Milliseconds 300
    [System.Windows.Forms.SendKeys]::SendWait("+{HOME}"); Start-Sleep -Milliseconds 300
    Send-Lamhix $Exe "ai on" "{ENTER}"; Start-Sleep 1.5; Save-LamhixWindow "$Out\ai-text.png"
    Result "commands for a text" ((Read-Log).Contains("commands for 15 characters")) "they are shown for what is selected"
    Send-LamhixKeys "fix"; Start-Sleep -Milliseconds 400; Send-LamhixKeys "{ENTER}"
    Wait-Answer 5; Save-LamhixWindow "$Out\ai-selected.png"
    Result "the selected text" ((Read-Log).Contains("the AI answered: the sky is blue")) "it was read, and the answer shown"
    Send-LamhixKeys "{ENTER}"; Start-Sleep 1.5
    $text = (Get-Content $state -Encoding UTF8 | Select-Object -Skip 1) -join " "
    Result "replace it" ($text -eq "the sky is blue") "the window says: $text"
    $got = [System.Windows.Forms.Clipboard]::GetText()
    Result "clipboard kept" ($got -eq "copied before") "the clipboard has: $got"
}
Stop-Process -Id $form.Id -ErrorAction SilentlyContinue

# Signed out, Settings lets it sign in, with its own sign-in.
[IO.File]::WriteAllText("$asked.signed-out", "")
Set-Answers "claude-code"
Send-Lamhix $Exe "lamhix settings" "{ENTER}"; Start-Sleep -Seconds 1
Send-LamhixKeys "{TAB 5}"; Start-Sleep -Seconds 2
Send-LamhixKeys "{DOWN 2}"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-signed-out.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Seconds 5; Save-LamhixWindow "$Out\ai-signed-in.png"
Result "sign in to Claude Code" ((Read-Log).Contains("signed in to Claude Code") -and -not (Test-Path "$asked.signed-out")) "with its own sign-in"
Remove-Item "$asked.signed-out" -ErrorAction SilentlyContinue

$before = Count-Answers
Set-Answers "claude-code"
Send-Lamhix $Exe "ai why is the sky blue" "{ENTER}"
Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-claude.png"
Result "Claude Code" ((Count-Answers) -eq $before + 1 -and (Get-Content $asked -Tail 1).Contains("--print")) "its program was asked"

& $Exe hide
Stop-Process -Id $server.Id -ErrorAction SilentlyContinue
Get-TestLamhix | Stop-Process -Force
if ($copiedBefore) { [System.Windows.Forms.Clipboard]::SetText($copiedBefore) }
if ($script:fails) { exit 1 }
