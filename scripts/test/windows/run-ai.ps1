# Asking the AI, on Windows: a question and one more, copying the answer, several
# conversations, a command on selected text and what it changes, writing something new, a
# picture and a part of the screen with a question, other models, the web, and Claude Code.
# Those who answer are made up (scripts\test\ai.py), so it needs no account and sends
# nothing; it needs Python. Hands off the keyboard and the mouse while it runs (about two
# minutes): it types into a window of its own and into the test copy, never anywhere else.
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

Send-Lamhix $Exe "ai on selected text" "{ENTER}"; Start-Sleep 1; & $Exe hide
Result "choose one first" ([bool](Select-String -Path $log -Pattern "settings opened" -Quiet)) "its settings open"

Set-Answers "ollama"
Send-Lamhix $Exe "ai why is the sky blue" "{ENTER}"
Wait-Answer 1; Save-LamhixWindow "$Out\ai-answer.png"
Result "a question" ((Count-Answers) -eq 1) "asked and answered"
# A part of the answer, and of what is typed: its first line is 142 below the top.
function Read-Copied { Send-LamhixKeys "^c"; Start-Sleep -Milliseconds 300; [System.Windows.Forms.Clipboard]::GetText() -replace "`r", "" }
Use-LamhixMouse 254 142 -Times 2; Save-LamhixWindow "$Out\ai-word.png"
$got = Read-Copied; Result "copy a word" ($got -eq "sky") "the clipboard has: $got"
Use-LamhixMouse 208 142 700 175; Save-LamhixWindow "$Out\ai-part.png"
$got = Read-Copied
Result "copy a part" ($got -eq "The sky is blue because air scatters blue light the most.`n`n$([char]0x2022) Red goes straight on") "the clipboard has: $got"
Send-LamhixKeys "paint it blue"; Use-LamhixMouse 60 32 -Times 2; Save-LamhixWindow "$Out\ai-typed-word.png"
$got = Read-Copied; Start-Sleep -Milliseconds 600
Use-LamhixMouse 60 32 -Times 3; $all = Read-Copied; Send-LamhixKeys "{DELETE}"
Result "select what is typed" ($got -eq "paint" -and $all -eq "paint it blue") "the clipboard had: $got, $all"
Send-LamhixKeys "and at night"; Send-LamhixKeys "{ENTER}"
Wait-Answer 2; Save-LamhixWindow "$Out\ai-more.png"
Result "one more" ((Read-Log).Contains("the AI answered: That was question 2")) "with what was said before"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 600
$got = [System.Windows.Forms.Clipboard]::GetText()
Result "copy the answer" ($got -eq "That was question 2.") "the clipboard has: $got"

# The arrow at the top goes back to the search, which stays open.
Send-Lamhix $Exe "ai" "{ENTER}"; Start-Sleep -Milliseconds 600
Use-LamhixMouse 26 31; Send-LamhixKeys "6*7"; Save-LamhixWindow "$Out\ai-back.png"
Result "the arrow back" ((Read-Log) -match '(?s)back with the arrow.*results for "6\*7": 42') "from a chat to the search"

# Another conversation, and between the two in the list on the left.
Send-Lamhix $Exe "ai" "{ENTER}"; Start-Sleep -Milliseconds 600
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
$opened = ((Read-Log) -split "conversation opened").Count
Send-Lamhix $Exe "" ""; Save-LamhixWindow "$Out\ai-button.png"; Click-Lamhix 655 30; Start-Sleep -Milliseconds 500
Result "the AI button" (((Read-Log) -split "conversation opened").Count -eq $opened + 1) "beside the settings, it opens the chats"
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP}{ENTER}"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-delete.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 700
$kept = Get-Content $chats -Raw -Encoding UTF8
Result "delete a chat" (-not $kept.Contains("and in winter") -and $kept.Contains("name three planets")) "one is gone, the other stays"
Send-LamhixKeys "^z"; Start-Sleep -Milliseconds 700
Result "undo it" ((Get-Content $chats -Raw -Encoding UTF8).Contains("and in winter")) "it is back"
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP}{ENTER}{ENTER}"; Start-Sleep -Milliseconds 700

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
    Result "what changed" ((Read-Log).Contains("changes shown: 2,")) "the word that went and the one that came"
    Send-LamhixKeys "{ENTER}"; Start-Sleep 1.5
    $text = (Get-Content $state -Encoding UTF8 | Select-Object -Skip 1) -join " "
    Result "replace it" ($text -eq "the sky is blue") "the window says: $text"
    $got = [System.Windows.Forms.Clipboard]::GetText()
    Result "clipboard kept" ($got -eq "copied before") "the clipboard has: $got"

    # While the new text is selected, the old one can take its place.
    [LamhixTestWin]::SetForegroundWindow($handle) | Out-Null; Start-Sleep -Milliseconds 300
    [System.Windows.Forms.SendKeys]::SendWait("^{HOME}^+{END}"); Start-Sleep -Milliseconds 300
    Send-Lamhix $Exe "undo last" "{ENTER}"; Start-Sleep 1.5
    $text = (Get-Content $state -Encoding UTF8 | Select-Object -Skip 1) -join " "
    Result "undo the text" ($text -eq "teh sky is blue") "the window says: $text"

    # With nothing to begin with it writes, and that goes where the cursor is.
    $before = Count-Answers
    Send-Lamhix $Exe "write with ai" "{ENTER}"; Start-Sleep -Milliseconds 600
    Send-LamhixKeys "a short note"; Send-LamhixKeys "{ENTER}"
    Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-write.png"
    Send-LamhixKeys "{ENTER}"; Start-Sleep 1.5
    $text = (Get-Content $state -Encoding UTF8 | Select-Object -Skip 1) -join " "
    Result "write" ($text.Contains("Here is a note")) "the window says: $text"
}
Stop-Process -Id $form.Id -ErrorAction SilentlyContinue

# A picture goes with a question, and another model can answer it.
function Last-Asked { Get-Content $asked -Tail 1 }
$before = Count-Answers
[System.Windows.Forms.Clipboard]::SetImage([System.Drawing.Image]::FromFile("$Root\assets\lamhix-256.png"))
Send-Lamhix $Exe "ai" "{ENTER}"; Start-Sleep -Milliseconds 500
Send-LamhixKeys "^n"; Send-LamhixKeys "^v"; Start-Sleep 1; Save-LamhixWindow "$Out\ai-picture.png"
Send-LamhixKeys "{ENTER}"; Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-picture-answer.png"
Result "a picture" ((Read-Log).Contains("files attached: 1") -and (Last-Asked).Contains('"files": 1')) "pasted, and sent with the question"
Send-LamhixKeys "^k"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-panel.png"
Send-LamhixKeys "{DOWN 2}{ENTER}"; Start-Sleep 2; Save-LamhixWindow "$Out\ai-models.png"
Send-LamhixKeys "{DOWN}{ENTER}"; Wait-Answer ($before + 2); Save-LamhixWindow "$Out\ai-another-model.png"
Result "another model" ((Last-Asked).Contains('"model": "pretend:2b"')) "it answers the same question"
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP 3}{ENTER}"; Start-Sleep -Milliseconds 400
Send-LamhixKeys " of circles"; Save-LamhixWindow "$Out\ai-rename.png"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP 2}{ENTER}"; Start-Sleep -Milliseconds 700; Save-LamhixWindow "$Out\ai-pinned.png"
$kept = Get-Content $chats -Raw -Encoding UTF8
Result "name and pin a chat" ($kept.Contains(' of circles"') -and $kept.Contains('"pinned":true')) "both are kept"
# A right-click on a chat has only what is about all of it: rename, pin, settings, delete.
Click-Lamhix 90 146 -Right; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-right-click.png"
Send-LamhixKeys "{DOWN}{ENTER}"; Start-Sleep -Milliseconds 700
Result "right-click a chat" (-not (Get-Content $chats -Raw -Encoding UTF8).Contains('"pinned":true')) "its second action unpins it"
Send-LamhixKeys "^f"; Send-LamhixKeys "saturn"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-find.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400
Result "find a chat" (((Read-Log) -split "`n" -match "conversations found")[-1] -match " 1 conversations") "by a word in it"

# A part of the screen with a question.
$before = Count-Answers
$pointer = [System.Windows.Forms.Cursor]::Position
function Pointer([int]$X, [int]$Y) { [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point $X, $Y; Start-Sleep -Milliseconds 80 }
Pointer 200 200
Send-Lamhix $Exe "ai screen" "{ENTER}"; Start-Sleep 1
if (Test-LamhixInFront) {
    [LamhixTestWin]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Pointer 350 300; Pointer 500 400
    [LamhixTestWin]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 1.5
    Send-LamhixKeys "what is this"; Save-LamhixWindow "$Out\ai-screen.png"; Send-LamhixKeys "{ENTER}"; Wait-Answer ($before + 1)
    Result "the screen" ((Last-Asked).Contains('"what is this", "files": 1')) "the part goes with the question"
    # From the chat: what is typed stays, and so does the chat, also when nothing is picked.
    Send-LamhixKeys "and this"; Send-LamhixKeys "^s"; Start-Sleep 1; Send-LamhixKeys "{ESC}"; Start-Sleep 1
    Pointer 200 200; Send-LamhixKeys "^s"; Start-Sleep 1
    [LamhixTestWin]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Pointer 350 300; Pointer 500 400
    [LamhixTestWin]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 1.5
    Save-LamhixWindow "$Out\ai-screen-more.png"; Send-LamhixKeys "{ENTER}"; Wait-Answer ($before + 2)
    Result "the screen, in a chat" ((Last-Asked) -match '"what is this", "files": 1.*"and this", "files": 1') "it goes into the chat that is open"
} else { Result "the screen" $false "the screen was not covered" }
[System.Windows.Forms.Cursor]::Position = $pointer

# A model of its own for one command, in the settings.
Send-Lamhix $Exe "lamhix settings" "{ENTER}"; Start-Sleep 1
Send-LamhixKeys "{TAB 6}"; Start-Sleep 1; Save-LamhixWindow "$Out\ai-settings.png"
Send-LamhixKeys "{UP 4}"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-settings-commands.png"

# Signed out, Settings lets it sign in, with its own sign-in.
[IO.File]::WriteAllText("$asked.signed-out", "")
Set-Answers "claude-code"
Send-Lamhix $Exe "lamhix settings" "{ENTER}"; Start-Sleep -Seconds 1
Send-LamhixKeys "{TAB 6}"; Start-Sleep -Seconds 2
Send-LamhixKeys "{DOWN 5}"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-signed-out.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Seconds 5; Save-LamhixWindow "$Out\ai-signed-in.png"
Result "sign in to Claude Code" ((Read-Log).Contains("signed in to Claude Code") -and -not (Test-Path "$asked.signed-out")) "with its own sign-in"
Remove-Item "$asked.signed-out" -ErrorAction SilentlyContinue

$before = Count-Answers
Set-Answers "claude-code"
Send-Lamhix $Exe "ai why is the sky blue" "{ENTER}"
Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-claude.png"
Result "Claude Code" ((Count-Answers) -eq $before + 1 -and (Get-Content $asked -Tail 1).Contains("--print")) "its program was asked"

# With the web, the pages it is from are below the answer.
$rest = Get-Content $script:TestSettings -Encoding UTF8
[IO.File]::WriteAllLines($script:TestSettings, [string[]](@("ai_web = true") + $rest), (New-Object Text.UTF8Encoding $false)); & $Exe hide
$before = Count-Answers
Send-Lamhix $Exe "ai how is the weather" "{ENTER}"
Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-web.png"
Result "the web" ((Last-Asked).Contains("WebSearch") -and (Read-Log).Contains("sources: 2")) "with the pages it is from"

& $Exe hide
Stop-Process -Id $server.Id -ErrorAction SilentlyContinue
Get-TestLamhix | Stop-Process -Force
if ($copiedBefore) { [System.Windows.Forms.Clipboard]::SetText($copiedBefore) }
if ($script:fails) { exit 1 }
