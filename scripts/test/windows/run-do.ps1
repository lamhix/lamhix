param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
if (-not (Find-Python)) { Skip "say what to do" "Python isn't installed"; exit 0 }
Start-Part "do"
Start-MadeUpAI
function Result-Rows([string]$Name, [string]$Query, [string]$Begin) {
    Result $Name ((Get-Rows $Query).StartsWith($Begin)) (Get-Rows $Query)
}
function Result-Is([string]$Name, [string]$Line) { Result $Name ((Get-Settings).Contains($Line)) $Line }
function Result-Isnt([string]$Name, [string]$Line) { Result $Name (-not (Get-Settings).Contains($Line)) "no $Line" }
function Work-Out([string]$Query) { Open-Lamhix $Query ""; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500 }
function Send-Then([string]$Keys) { Send-LamhixKeys $Keys; Start-Sleep -Milliseconds 700 }
$query = "do dark theme"
Open-Lamhix $query ""
Result "without an AI" (-not (Get-Rows $query).Contains("Do: ")) (Get-Rows $query)
Set-Setting 'ai = "ollama"'; Set-Setting 'theme = "light"'
Open-Lamhix "do " ""; Save-LamhixWindow "$Out\do-page.png"
Result-Rows "the page" "do " "Turn the volume down"

Open-Lamhix $query ""; Result-Rows "with an AI" $query "Do: dark theme"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500; Save-LamhixWindow "$Out\do-one.png"
Result-Rows "what will change" $query "Theme: Light $([char]0x2192) Dark"
Result-Is "not before you say so" 'theme = "light"'
Send-Then "{ENTER}"; Save-LamhixWindow "$Out\do-done.png"
Result-Is "change it" 'theme = "dark"'
Send-Then "^z"
Result-Is "take it back" 'theme = "light"'

$query = "do dark theme, blue and no clipboard, thanks"
Work-Out $query; Save-LamhixWindow "$Out\do-several.png"
Result-Rows "several" $query "Do these 3 steps"
Send-Then "{ENTER}"
Result-Is "all of them" 'theme = "dark"'; Result-Is "and the colour" 'accent = "blue"'; Result-Is "and the clipboard" 'clipboard_history = false'
Send-Then "^z"
Result-Is "back at once" 'theme = "light"'; Result-Isnt "with the rest" 'clipboard_history = false'
Work-Out $query; Send-Then "{DOWN}{ENTER}"
Result-Is "one of them" 'theme = "dark"'; Result-Isnt "and no other" 'accent = "blue"'
Send-Then "^z"

$query = "do blue and show the clipboard"
Work-Out $query; Result-Rows "a page comes last" $query "Do these 2 steps | Accent colour: "
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500; Save-LamhixWindow "$Out\do-page-last.png"
Result-Is "the setting" 'accent = "blue"'
Result "and the page" (Test-Log 'results for "clip "') ""

$query = "do clipboard with ctrl shift y"
Work-Out $query; Result-Rows "a hotkey" $query "Hotkey of Clipboard History: "
Send-Then "{ENTER}"; Result-Is "give it" '"mode:clipboard" = "Ctrl+Shift+Y"'
$query = "do lock with ctrl shift y"
Work-Out $query; Save-LamhixWindow "$Out\do-taken.png"; Send-Then "{ENTER}"
Result-Is "take the keys" '= "Ctrl+Shift+Y"'; Result-Isnt "from the other" '"mode:clipboard" = "Ctrl+Shift+Y"'
Send-Then "^z"; Result-Is "give them back" '"mode:clipboard" = "Ctrl+Shift+Y"'

Work-Out "do shut down"; Send-Then "{ENTER}"; Save-LamhixWindow "$Out\do-care.png"
Result "shutting down" (-not (Test-Log "step: Shut Down")) "one Enter isn't enough"

$query = "do something else"
Work-Out $query; Save-LamhixWindow "$Out\do-asks.png"; Result-Rows "it asks" "do " "What should I do?"
Send-Then "dark theme"; Result-Rows "an answer" "do dark theme" "Answer: dark theme"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500; Save-LamhixWindow "$Out\do-answered.png"
Result "with the question" ((Get-LastAsked) -match "something else.*What should I do\?.*dark theme") "the first words and the question go along"
Send-Then "{ENTER}"; Result-Is "and it is done" 'theme = "dark"'; Send-Then "^z"
$query = "do wait for the tea"
Work-Out $query; Result-Rows "a timer" $query "Start a 20:00 timer"; Send-Then "{ENTER}"
Open-Lamhix "timer" ""; Result-Rows "it runs" "timer" "19:"
$query = "do which timers"
Work-Out $query; Result-Rows "all timers" $query "Open Timers"
$query = "do half as loud"
Work-Out $query; Result-Rows "a level of sound" $query "Volume: 50%"
$query = "use the dark theme"
Open-Lamhix $query ""
Result "without the word" (-not (Get-Rows $query).Contains("Do: ")) (Get-Rows $query)
Set-Setting "do_without_word = true"
Open-Lamhix $query ""; Save-LamhixWindow "$Out\do-without-word.png"; Result-Rows "when chosen" $query "Do: use the dark theme"
Send-Then "{ENTER}"; Start-Sleep -Milliseconds 1500; Result-Rows "its step" $query "Theme: "
Send-Then "{ENTER}"; Result-Is "and it changes" 'theme = "dark"'; Send-Then "^z"
$query = "best coffee in amman"
Open-Lamhix $query ""
Result "no request" (Get-Rows $query).Contains(" | Do: best coffee") (Get-Rows $query)
Set-Setting "do_without_word = false"
$query = "do pink"
Work-Out $query; Result-Rows "what can't be" $query "Accent colour can't be "
$before = @(Get-Content $script:asked).Count
$query = "do the key is sk-0123456789abcdefghijkl"
Work-Out $query; Save-LamhixWindow "$Out\do-key.png"
Result "keys stay here" (@(Get-Content $script:asked).Count -eq $before) (Get-Rows $query)

Set-Setting 'ai_do = "ollama pretend:2b"'
Work-Out "do blue, please"
Result "its own model" ((Get-LastAsked).Contains('"model": "pretend:2b"')) "pretend:2b"

$open = @(Get-Process notepad -ErrorAction SilentlyContinue)
if ($open.Count) { Skip "open at a place" "Notepad is in use" }
else {
    $query = "do open Notepad left"
    Work-Out $query; Result-Rows "open at a place" $query "Open Notepad: Left Half"
    Send-LamhixKeys "{ENTER}"
    [void](Wait-For { Test-Log "workspace Notepad is open" } 20)
    Result "it is there" (Test-Log "workspace Notepad is open .* 1 of 1 windows") (Get-Last "workspace Notepad")
    Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process
}
Stop-MadeUpAI
Stop-Part
