param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
if (-not (Find-Python)) { Skip "ask the AI" "Python isn't installed"; exit 0 }
Start-Part "ai"
$copiedBefore = $Clip::GetText()
Start-MadeUpAI
$chats = "$data\chats.json"
function Set-Answers([string]$Who) { Set-Setting "ai = `"$Who`"" }
function Read-Copied { Send-LamhixKeys "^c"; Start-Sleep -Milliseconds 300; $Clip::GetText() -replace "`r", "" }

Open-Lamhix "why is the sky blue" ""
Result "off at first" (-not (Get-Rows "why is the sky blue").Contains("Ollama")) "nobody is offered until one is chosen"
Open-Lamhix "ai on selected text" "{ENTER}"; Start-Sleep 1; Hide-Lamhix
Result "choose one first" (Test-Log "settings opened") "its settings open"

Set-Answers "ollama"
$typed = "$([char]0x0634)$([char]0x0647)"
Open-Lamhix $typed ""; Save-LamhixWindow "$Out\ai-other-layout.png"; $got = Get-Rows $typed
Result "ai, typed in Arabic letters" ($got.StartsWith("AI | ") -and -not $got.Contains("Clipboard History")) "found: $got"
Open-Lamhix "ai why is the sky blue" "{ENTER}"
Wait-Answer 1; Save-LamhixWindow "$Out\ai-answer.png"
Result "a question" ((Get-Answers) -eq 1) "asked and answered"
Use-LamhixMouse 254 142 -Times 2; Save-LamhixWindow "$Out\ai-word.png"
$got = Read-Copied; Result "copy a word" ($got -eq "sky") "the clipboard has: $got"
Use-LamhixMouse 208 142 700 175; Save-LamhixWindow "$Out\ai-part.png"
$got = Read-Copied
Result "copy a part" ($got -eq "The sky is blue because air scatters blue light the most.`n`n$([char]0x2022) Red goes straight on") "the clipboard has: $got"
Send-LamhixKeys "paint it blue"; Use-LamhixMouse 60 32 -Times 2; Save-LamhixWindow "$Out\ai-typed-word.png"
$got = Read-Copied; Start-Sleep -Milliseconds 600
Use-LamhixMouse 60 32 -Times 3; $all = Read-Copied; Send-LamhixKeys "{DELETE}"
Result "select what is typed" ($got -eq "paint" -and $all -eq "paint it blue") "the clipboard had: $got, $all"
$Clip::SetText("apple`r`nbanana`r`ncherry"); Send-LamhixKeys "^v"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-rows.png"
Use-LamhixMouse 70 60 -Times 2; $got = Read-Copied; Send-LamhixKeys "^a{DELETE}"
Result "three lines" ($got -eq "banana") "each has its own row; the clipboard has: $got"
$Clip::SetText((1..16000) -join "`r`n"); Send-LamhixKeys "^v"; Start-Sleep 1
Use-LamhixMouse 70 60 -WheelUp 20; Save-LamhixWindow "$Out\ai-thousands.png"
Use-LamhixMouse 65 32 -Times 2; $got = Read-Copied; Send-LamhixKeys "^a{DELETE}"
Result "thousands of lines" ($got -match '^\d+$' -and [int]$got -lt 15990) "the wheel went up to line $got"
Send-LamhixKeys (("many words that go on " * 8) + "to the end"); Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-long.png"
Send-LamhixKeys "^a{DELETE}"
Look "a long text" "ai-long.png"
Send-LamhixKeys "and at night"; Send-LamhixKeys "{ENTER}"
Wait-Answer 2; Save-LamhixWindow "$Out\ai-more.png"
Result "one more" ((Read-Log).Contains("the AI answered: That was question 2")) "with what was said before"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 600
$got = $Clip::GetText()
Result "copy the answer" ($got -eq "That was question 2.") "the clipboard has: $got"

Open-Lamhix "ai" "{ENTER}"; Start-Sleep -Milliseconds 600
Test-ArrowBack

Open-Lamhix "ai" "{ENTER}"; Start-Sleep -Milliseconds 600
Send-LamhixKeys "^n"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-new.png"
Send-LamhixKeys "name three planets"; Send-LamhixKeys "{ENTER}"
Wait-Answer 3; Save-LamhixWindow "$Out\ai-chats.png"
$last = Get-LastAsked
Result "a new chat" ($last.Contains("name three planets") -and -not $last.Contains("and at night")) "it knows nothing of the other"
Send-LamhixKeys "{TAB}"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-other.png"
Send-LamhixKeys "and in winter"; Send-LamhixKeys "{ENTER}"
Wait-Answer 4; Start-Sleep -Milliseconds 500
Result "the other chat" ((Get-LastAsked).Contains("and at night")) "Tab goes to it, and it goes on"
$kept = Get-Content $chats -Raw -Encoding UTF8
Result "kept" ($kept.Contains("and in winter") -and $kept.Contains("name three planets")) "both are on the disk"
$opened = (Get-Count "conversation opened")
Open-Lamhix "" ""; Save-LamhixWindow "$Out\ai-button.png"; Click-Lamhix 655 30; Start-Sleep -Milliseconds 500
Result "the AI button" ((Get-Count "conversation opened") -eq $opened + 1) "beside the settings, it opens the chats"
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP}{ENTER}"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-delete.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 700
$kept = Get-Content $chats -Raw -Encoding UTF8
Result "delete a chat" (-not $kept.Contains("and in winter") -and $kept.Contains("name three planets")) "one is gone, the other stays"
Send-LamhixKeys "^z"; Start-Sleep -Milliseconds 700
Result "undo it" ((Get-Content $chats -Raw -Encoding UTF8).Contains("and in winter")) "it is back"
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP}{ENTER}{ENTER}"; Start-Sleep -Milliseconds 700

$Clip::SetText("copied before")
Start-Form
[System.Windows.Forms.SendKeys]::SendWait("teh sky is blue"); Start-Sleep -Milliseconds 300
[System.Windows.Forms.SendKeys]::SendWait("+{HOME}"); Start-Sleep -Milliseconds 300
Open-Lamhix "ai on" "{ENTER}"; Start-Sleep 1.5; Save-LamhixWindow "$Out\ai-text.png"
Result "commands for a text" ((Read-Log).Contains("commands for 15 characters")) "they are shown for what is selected"
Send-LamhixKeys "fix"; Start-Sleep -Milliseconds 400; Send-LamhixKeys "{ENTER}"
Wait-Answer 5; Save-LamhixWindow "$Out\ai-selected.png"
Result "the selected text" ((Read-Log).Contains("the AI answered: the sky is blue")) "it was read, and the answer shown"
Result "what changed" ((Read-Log).Contains("changes shown: 2,")) "the word that went and the one that came"
Send-LamhixKeys "{ENTER}"; Start-Sleep 1.5
$text = Get-FormText
Result "replace it" ($text -eq "the sky is blue") "the window says: $text"
$got = $Clip::GetText()
Result "clipboard kept" ($got -eq "copied before") "the clipboard has: $got"

Focus-Form
[System.Windows.Forms.SendKeys]::SendWait("^{HOME}^+{END}"); Start-Sleep -Milliseconds 300
Open-Lamhix "undo last" "{ENTER}"; Start-Sleep 1.5
$text = Get-FormText
Result "undo the text" ($text -eq "teh sky is blue") "the window says: $text"

$before = Get-Answers
Open-Lamhix "write with ai" "{ENTER}"; Start-Sleep -Milliseconds 600
Send-LamhixKeys "a short note"; Send-LamhixKeys "{ENTER}"
Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-write.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep 1.5
$text = Get-FormText
Result "write" ($text.Contains("Here is a note")) "the window says: $text"
Stop-Form

$before = Get-Answers
$Clip::SetImage([System.Drawing.Image]::FromFile("$Root\assets\lamhix-256.png"))
Open-Lamhix "ai" "{ENTER}"; Start-Sleep -Milliseconds 500
Send-LamhixKeys "^n"; Send-LamhixKeys "^v"; Start-Sleep 1; Save-LamhixWindow "$Out\ai-picture.png"
Send-LamhixKeys "{ENTER}"; Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-picture-answer.png"
Result "a picture" ((Read-Log).Contains("files attached: 1") -and (Get-LastAsked).Contains('"files": 1')) "pasted, and sent with the question"
Send-LamhixKeys "^k"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-panel.png"
Send-LamhixKeys "{DOWN 2}{ENTER}"; Start-Sleep 2; Save-LamhixWindow "$Out\ai-models.png"
Send-LamhixKeys "{DOWN}{ENTER}"; Wait-Answer ($before + 2); Save-LamhixWindow "$Out\ai-another-model.png"
Result "another model" ((Get-LastAsked).Contains('"model": "pretend:2b"')) "it answers the same question"
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP 3}{ENTER}"; Start-Sleep -Milliseconds 400
Send-LamhixKeys " of circles"; Save-LamhixWindow "$Out\ai-rename.png"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
Send-LamhixKeys "^k"; Send-LamhixKeys "{UP 2}{ENTER}"; Start-Sleep -Milliseconds 700; Save-LamhixWindow "$Out\ai-pinned.png"
$kept = Get-Content $chats -Raw -Encoding UTF8
Result "name and pin a chat" ($kept.Contains(' of circles"') -and $kept.Contains('"pinned":true')) "both are kept"
Click-Lamhix 90 146 -Right; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-right-click.png"
Send-LamhixKeys "{DOWN}{ENTER}"; Start-Sleep -Milliseconds 700
Result "right-click a chat" (-not (Get-Content $chats -Raw -Encoding UTF8).Contains('"pinned":true')) "its second action unpins it"
Send-LamhixKeys "^f"; Send-LamhixKeys "saturn"; Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\ai-find.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400
Result "find a chat" (((Read-Log) -split "`n" -match "conversations found")[-1] -match " 1 conversations") "by a word in it"

$before = Get-Answers
$pointer = [System.Windows.Forms.Cursor]::Position
Set-Pointer 200 200
Open-Lamhix "ai screen" "{ENTER}"; Start-Sleep 1
if (Test-LamhixInFront) {
    [LamhixTestWin]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Set-Pointer 350 300; Set-Pointer 500 400
    [LamhixTestWin]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 1.5
    Send-LamhixKeys "what is this"; Save-LamhixWindow "$Out\ai-screen.png"; Send-LamhixKeys "{ENTER}"; Wait-Answer ($before + 1)
    Result "the screen" ((Get-LastAsked).Contains('"what is this", "files": 1')) "the part goes with the question"
    Send-LamhixKeys "and this"; Send-LamhixKeys "^s"; Start-Sleep 1; Send-LamhixKeys "{ESC}"; Start-Sleep 1
    Set-Pointer 200 200; Send-LamhixKeys "^s"; Start-Sleep 1
    [LamhixTestWin]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Set-Pointer 350 300; Set-Pointer 500 400
    [LamhixTestWin]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 1.5
    Save-LamhixWindow "$Out\ai-screen-more.png"; Send-LamhixKeys "{ENTER}"; Wait-Answer ($before + 2)
    Result "the screen, in a chat" ((Get-LastAsked) -match '"what is this", "files": 1.*"and this", "files": 1') "it goes into the chat that is open"
} else { Result "the screen" $false "the screen was not covered" }
[System.Windows.Forms.Cursor]::Position = $pointer

Open-Setting "model for questions"; Start-Sleep 1; Save-LamhixWindow "$Out\ai-settings.png"
Send-LamhixKeys "make shorter{ENTER}"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-settings-commands.png"

[IO.File]::WriteAllText("$script:asked.signed-out", "")
Set-Answers "claude-code"
Open-Setting "claude code account"; Start-Sleep -Seconds 2; Save-LamhixWindow "$Out\ai-signed-out.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Seconds 5; Save-LamhixWindow "$Out\ai-signed-in.png"
Result "sign in to Claude Code" ((Read-Log).Contains("signed in to Claude Code") -and -not (Test-Path "$script:asked.signed-out")) "with its own sign-in"
Remove-Item "$script:asked.signed-out" -ErrorAction SilentlyContinue

Set-Setting 'ai_added = ["ollama"]'; Set-Answers "ollama"
Open-Setting "add an ai"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\ai-add.png"
Send-LamhixKeys "{DOWN 3}{ENTER}"; Start-Sleep 1
Result "add a second AI" ((Get-Settings) -match '(?m)^ai_added = .*"claude-code"' -and (Get-Settings) -match '(?m)^ai = "ollama"') "the first one still answers"
Start-Sleep 2; Open-Setting "model for questions"; Send-LamhixKeys "{ENTER}"; Start-Sleep 1.5; Save-LamhixWindow "$Out\ai-several.png"
Send-LamhixKeys "{UP}{ENTER}"; Start-Sleep -Milliseconds 700; Save-LamhixWindow "$Out\ai-several-chosen.png"
Result "a model of the other" ((Get-Settings) -match '(?m)^ai = "claude-code"') "one list has the models of both"
$before = Get-Answers
Open-Lamhix "ai why is the sky blue" "{ENTER}"; Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-claude.png"
Result "Claude Code" ((Get-Answers) -eq $before + 1 -and (Get-LastAsked).Contains("--print")) "its program was asked"

Set-Setting "ai_web = true"
$before = Get-Answers
Open-Lamhix "ai how is the weather" "{ENTER}"
Wait-Answer ($before + 1); Save-LamhixWindow "$Out\ai-web.png"
Result "the web" ((Get-LastAsked).Contains("WebSearch") -and (Read-Log).Contains("sources: 2")) "with the pages it is from"

Set-Setting 'theme = "dark"'; Open-Lamhix "ai" "{ENTER}"; Start-Sleep -Milliseconds 600; Save-LamhixWindow "$Out\ai-dark.png"
Look "in the dark" "ai-dark.png"

Stop-MadeUpAI
Set-Answers "ollama"; Open-Lamhix "ai is anyone there" "{ENTER}"; Start-Sleep 3; Save-LamhixWindow "$Out\ai-problem.png"
Result "nobody answers" (Test-Log "the AI: Ollama isn't running") "it says what to do"
if ($copiedBefore) { $Clip::SetText($copiedBefore) }
Stop-Part
