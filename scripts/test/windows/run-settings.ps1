# Settings changed in one's own words: what a made-up AI (scripts\test\ai.py) works out is shown
# first, then changed, and taken back. It needs Python. About a minute.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-settings.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix-settings.log"
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Read-Log { @(Get-Content $log -Encoding UTF8 -ErrorAction SilentlyContinue) }
function Get-Rows([string]$Query) {
    $line = Read-Log | Where-Object { $_.Contains("results for `"$Query`": ") } | Select-Object -Last 1
    "$line" -replace '^.*?": ', ''
}
function Result-Rows([string]$Name, [string]$Query, [string]$Begin) {
    Result $Name ((Get-Rows $Query).StartsWith($Begin)) (Get-Rows $Query)
}
function Read-Settings { Get-Content $script:TestSettings -Raw -Encoding UTF8 }
function Result-Is([string]$Name, [string]$Line) { Result $Name ((Read-Settings).Contains($Line)) $Line }
function Result-Isnt([string]$Name, [string]$Line) { Result $Name (-not (Read-Settings).Contains($Line)) "no $Line" }
function Open-With([string]$Query) {
    & $Exe hide; Start-Sleep -Milliseconds 300
    Send-Lamhix $Exe $Query ""; Start-Sleep -Milliseconds 500
}
function Work-Out([string]$Query) { Open-With $Query; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500 }
function Send-Then([string]$Keys) { Send-LamhixKeys $Keys; Start-Sleep -Milliseconds 700 }
$asked = "$Out\settings-asked.jsonl"
[IO.File]::WriteAllText($asked, "")
$env:OLLAMA_HOST = "127.0.0.1:18768"
$server = Start-Process python -ArgumentList "`"$Root\scripts\test\ai.py`" serve 18768 `"$asked`"" -WindowStyle Hidden -PassThru
try {
    Start-Lamhix $Exe $log
    $query = "settings dark theme"
    Open-With $query
    Result "without an AI" (-not (Get-Rows $query).Contains("Change: ")) (Get-Rows $query)
    & $Exe hide
    $rest = @(Get-Content $script:TestSettings -Encoding UTF8 | Where-Object { $_ -notmatch "^theme" })
    [IO.File]::WriteAllLines($script:TestSettings, @('ai = "ollama"', 'theme = "light"') + $rest); Start-Sleep 1
    Open-With "settings "; Save-LamhixWindow "$Out\settings-page.png"
    Result-Rows "the page" "settings " "Lamhix Settings"

    Open-With $query; Result-Rows "with an AI" $query "Change: dark theme"
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500; Save-LamhixWindow "$Out\settings-one.png"
    Result-Rows "what will change" $query "Theme: Light $([char]0x2192) Dark"
    Result-Is "not before you say so" 'theme = "light"'
    Send-Then "{ENTER}"; Save-LamhixWindow "$Out\settings-done.png"
    Result-Is "change it" 'theme = "dark"'
    Send-Then "^z"
    Result-Is "take it back" 'theme = "light"'

    $query = "settings dark theme, blue and no clipboard, thanks"
    Work-Out $query; Save-LamhixWindow "$Out\settings-several.png"
    Result-Rows "several" $query "Make these 3 changes"
    Send-Then "{ENTER}"
    Result-Is "all of them" 'theme = "dark"'; Result-Is "and the colour" 'accent = "blue"'; Result-Is "and the clipboard" 'clipboard_history = false'
    Send-Then "^z"
    Result-Is "back at once" 'theme = "light"'; Result-Isnt "with the rest" 'clipboard_history = false'
    Work-Out $query; Send-Then "{DOWN}{ENTER}"
    Result-Is "one of them" 'theme = "dark"'; Result-Isnt "and no other" 'accent = "blue"'

    $query = "settings clipboard with ctrl shift y"
    Work-Out $query; Result-Rows "a hotkey" $query "Hotkey of Clipboard History: "
    Send-Then "{ENTER}"; Result-Is "give it" '"mode:clipboard" = "Ctrl+Shift+Y"'
    $query = "settings lock with ctrl shift y"
    Work-Out $query; Save-LamhixWindow "$Out\settings-taken.png"; Send-Then "{ENTER}"
    Result-Is "take the keys" '= "Ctrl+Shift+Y"'; Result-Isnt "from the other" '"mode:clipboard" = "Ctrl+Shift+Y"'
    Send-Then "^z"; Result-Is "give them back" '"mode:clipboard" = "Ctrl+Shift+Y"'

    $query = "settings something else"
    Work-Out $query; Result-Rows "not understood" $query "What should change?"
    $query = "settings pink"
    Work-Out $query; Result-Rows "what can't be" $query "Accent colour can't be "
    $before = @(Get-Content $asked).Count
    $query = "settings the key is sk-0123456789abcdefghijkl"
    Work-Out $query; Save-LamhixWindow "$Out\settings-key.png"
    Result "keys stay here" (@(Get-Content $asked).Count -eq $before) (Get-Rows $query)
    & $Exe hide
}
finally {
    Get-TestLamhix | Stop-Process -Force
    Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
}
if ($script:fails) { "$($script:fails) failed"; exit 1 }
"All passed"
