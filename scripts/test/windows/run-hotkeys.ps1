# Hotkeys and short names of single results: set from the action panel, used in another
# app, turned down when taken, and shown in the settings. Then fixing text typed with the
# wrong keyboard layout, in place, with the clipboard left as it was. Uses its own test window, and
# presses keys only while that window or the test copy is in front (about a minute).
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-hotkeys.ps1
# -Part hotkeys or -Part fix runs one half.
param([string]$Exe = "", [string]$Out = "", [ValidateSet("all", "hotkeys", "fix")][string]$Part = "all")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix-hotkeys.log"
$state = "$Out\testform-hotkeys.txt"
Remove-Item $state -ErrorAction SilentlyContinue
Start-Lamhix $Exe $log

$form = Start-Process powershell -PassThru -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\testform.ps1`" -Out `"$state`""
for ($i = 0; $i -lt 20 -and -not (Test-Path $state); $i++) { Start-Sleep -Milliseconds 500 }
$handle = (Get-Process -Id $form.Id).MainWindowHandle
function Focus-Form {
    [LamhixTestWin]::SetForegroundWindow($handle) | Out-Null; Start-Sleep -Milliseconds 300
    if ([LamhixTestWin]::GetForegroundWindow() -ne $handle) { throw "The test window is not in front; stopping before any key is pressed." }
}
function Press([string]$Keys) { [System.Windows.Forms.SendKeys]::SendWait($Keys); Start-Sleep -Milliseconds 900 }
function Form-Lines {
    # Empty while the window is writing it: look again.
    for ($i = 0; $i -lt 5; $i++) {
        $lines = @(Get-Content $state -Encoding UTF8 -ErrorAction SilentlyContinue)
        if ($lines.Count -gt 1) { break }
        Start-Sleep -Milliseconds 100
    }
    $lines
}
function Form-Text { ((Form-Lines | Select-Object -Skip 1) -join " ").Trim() }
$script:fails = 0
$copiedBefore = [System.Windows.Forms.Clipboard]::GetText()
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Settings-Have([string]$Line) { (Get-Content $script:TestSettings -Encoding UTF8) -contains $Line }
function Last-Results { (Select-String -Path $log -Pattern "results for .*" | Select-Object -Last 1).Matches[0].Value }
Focus-Form

if ($Part -ne "fix") {
Send-Lamhix $Exe "" ""
$open = Test-LamhixInFront
Focus-Form
Result "another window" ($open -and -not (Get-TestLamhix | Where-Object { $_.MainWindowHandle -ne 0 })) "going to it hides Lamhix"
# The last two actions are "Set hotkey..." and "Set short name...".
Send-Lamhix $Exe "sig" "^k{UP}{UP}{ENTER}"
Save-LamhixWindow "$Out\hotkeys-record.png"
# Saved at once.
Send-LamhixKeys "^%+{F10}"
Result "set a hotkey" (Settings-Have '"snippet:sig" = "Ctrl+Alt+Shift+F10"') "from Ctrl+K on a snippet"
Save-LamhixWindow "$Out\hotkeys-row.png"
& $Exe hide; Focus-Form
Press "^%+{F10}"
Result "use it in an app" ((Form-Text) -like "Best regards,*Sam") (Form-Text)

Send-Lamhix $Exe "stamp" "^k{UP}{UP}{ENTER}"
Send-LamhixKeys "^%+{F10}"
Save-LamhixWindow "$Out\hotkeys-taken.png"
Send-LamhixKeys "{ESC}"
Result "taken by another" (-not (Settings-Have '"snippet:stamp" = "Ctrl+Alt+Shift+F10"')) "hotkeys-taken.png says who has it"

# Two steps: the combination, let go, then a plain letter, which stays free otherwise.
Send-Lamhix $Exe "stamp" "^k{UP}{UP}{ENTER}"
Send-LamhixKeys "^%+{F5}"
Result "saved with one step" (Settings-Have '"snippet:stamp" = "Ctrl+Alt+Shift+F5"') "before a second is added"
# The menu is now: change, add a second key, remove, short name.
Send-LamhixKeys "^k{UP}{UP}{UP}{ENTER}"
Save-LamhixWindow "$Out\hotkeys-first-step.png"
Send-LamhixKeys "w"
Save-LamhixWindow "$Out\hotkeys-two-steps.png"
Result "set two steps" (Settings-Have '"snippet:stamp" = "Ctrl+Alt+Shift+F5 then W"') "hotkeys-first-step.png waits for the second"
& $Exe hide; Focus-Form
Press "^{HOME}^+{END}{DEL}"; Press "w"; Press "^%+{F5}"; Press "w"
$text = Form-Text
Result "use two steps" ($text -like "wChecked on *") $text
Press "^{HOME}^+{END}{DEL}"; Press "^%+{F5}"; Start-Sleep 2; Press "w"
Result "only for a moment" ((Form-Text) -eq "w") "w typed later is a w: $(Form-Text)"

# The mouse: a click in the menu stays there, and doesn't open the row below it.
Send-Lamhix $Exe "f downloads" ""
Click-Lamhix 300 95 -Right
Save-LamhixWindow "$Out\hotkeys-menu.png"
Click-Lamhix 340 283
Save-LamhixWindow "$Out\hotkeys-menu-clicked.png"
Result "click in the menu" (Test-LamhixInFront) "hotkeys-menu-clicked.png asks for the keys"
Send-LamhixKeys "{ESC}"; & $Exe hide

Send-Lamhix $Exe "stamp" "^k{UP}{ENTER}"
Send-LamhixKeys "qq"
Save-LamhixWindow "$Out\hotkeys-name.png"
Send-LamhixKeys "{ENTER}"
Send-Lamhix $Exe "qq" ""
Result "short name" ((Settings-Have '"snippet:stamp" = "qq"') -and (Last-Results) -match 'results for "qq": stamp') (Last-Results)
& $Exe hide
# With a space after it, the page it is for opens and the rest is typed there.
Send-Lamhix $Exe "clipboard history" "^k{UP}{ENTER}"
Send-LamhixKeys "hh"; Send-LamhixKeys "{ENTER}"
Send-Lamhix $Exe "" "hh zz"
Save-LamhixWindow "$Out\hotkeys-name-space.png"
Result "and a space" ((Last-Results) -match 'results for "clip zz"') (Last-Results)
& $Exe hide

# Settings: the Hotkeys section, one right of General; its suggestions come last,
# the clipboard history, text from the screen and fixing text.
Send-Lamhix $Exe "" "^,{RIGHT}{UP}{UP}{UP}{ENTER}"
Send-LamhixKeys "^%+{F9}"; Send-LamhixKeys "{ENTER}"
Save-LamhixWindow "$Out\hotkeys-settings.png"
Result "set in the settings" (Settings-Have '"mode:clipboard" = "Ctrl+Alt+Shift+F9"') "hotkeys-settings.png"
Send-LamhixKeys "{ESC}"; & $Exe hide; Focus-Form
Press "^%+{F9}"
$open = Test-LamhixInFront
Save-LamhixWindow "$Out\hotkeys-clipboard.png"
if ($open) { Press "^%+{F9}" }
Result "open, then close" ($open -and -not (Test-LamhixInFront)) "clipboard history from its own hotkey"

# Written in settings.toml by hand: one that asks first, and one for a window layout.
$text = [IO.File]::ReadAllText($script:TestSettings) -replace '(?m)^\[hotkeys\]\r?\n', "[hotkeys]`n`"cmd:clearclipboard`" = `"Ctrl+Alt+Shift+F8`"`n`"layout:left`" = `"Ctrl+Alt+Shift+F7`"`n"
[IO.File]::WriteAllText($script:TestSettings, $text, (New-Object Text.UTF8Encoding $false))
Send-Lamhix $Exe "" ""; & $Exe hide; Focus-Form
Press "^%+{F8}"
Save-LamhixWindow "$Out\hotkeys-asks.png"
Result "asks first" (-not (Select-String -Path $log -Pattern "run ClearClipboard" -Quiet)) "hotkeys-asks.png waits for a second Enter"
& $Exe hide; Focus-Form
Press "^%+{F7}"
$b = (Form-Lines | Select-Object -First 1) -split ","
$wa = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
Result "window layout" ([math]::Abs(([int]$b[0] + [int]$b[2]) - ($wa.X + $wa.Width / 2)) -le 10) "rect $($b -join ',')"

}
if ($Part -ne "hotkeys") {
$text = [IO.File]::ReadAllText($script:TestSettings)
if ($text -notmatch '(?m)^\[hotkeys\]') { $text += "`n[hotkeys]`n" }
$text = $text -replace '(?m)^\[hotkeys\]\r?\n', "[hotkeys]`n`"cmd:fixlayout`" = `"Ctrl+Alt+Shift+F6`"`n"
[IO.File]::WriteAllText($script:TestSettings, $text, (New-Object Text.UTF8Encoding $false))
Send-Lamhix $Exe "" ""; & $Exe hide
# Text typed with the wrong layout on, selected and fixed in place, both ways, while a file
# is on the clipboard. (Arabic by code: Windows PowerShell reads this file as ANSI.)
function From-Codes([int[]]$Codes) { [string]::new([char[]]$Codes) }
$salam = From-Codes 0x627, 0x644, 0x633, 0x644, 0x627, 0x645
$chrome = From-Codes 0x624, 0x627, 0x642, 0x62E, 0x629, 0x62B
function Fix-Text([string]$Typed) {
    Focus-Form
    [System.Windows.Forms.Clipboard]::SetText($Typed)
    Press "^{HOME}^+{END}^v"
    $files = New-Object System.Collections.Specialized.StringCollection
    [void]$files.Add($script:TestSettings)
    [System.Windows.Forms.Clipboard]::SetFileDropList($files)
    Press "^{HOME}^+{END}"
    Press "^%+{F6}"
    Start-Sleep -Milliseconds 600
    Form-Text
}
$fixed = Fix-Text "hgsghl"
Result "fix to Arabic" ($fixed -eq $salam) "hgsghl became $fixed"
$fixed = Fix-Text $chrome
Result "fix to English" ($fixed -eq "chrome") "became $fixed"
# Keyboards that this computer doesn't have: Georgian, and Korean with its syllables.
$fixed = Fix-Text (From-Codes 0x10D2, 0x10D0, 0x10DB, 0x10D0, 0x10E0, 0x10EF, 0x10DD, 0x10D1, 0x10D0)
Result "fix from Georgian" ($fixed -eq "gamarjoba") "became $fixed"
$fixed = Fix-Text (From-Codes 0xCD08, 0xAC1C, 0x3161, 0x3137)
Result "fix from Korean" ($fixed -eq "chrome") "became $fixed"
$files = [System.Windows.Forms.Clipboard]::GetFileDropList()
Result "clipboard kept" ($files.Count -eq 1 -and $files[0] -eq $script:TestSettings) "the copied file is still there: $files"
$clips = Get-Content "$env:APPDATA\lamhix-test\clipboard.json" -Raw -Encoding UTF8
Result "not in the history" (-not $clips.Contains($salam)) "fixed text is not recorded as copied"
# Nothing selected: nothing changes.
Press "^{END}"; Press "^%+{F6}"; Start-Sleep 1
Result "nothing selected" ((Form-Text) -eq "chrome") "still $(Form-Text); a notification says to select text first"
}
if ($copiedBefore) { [System.Windows.Forms.Clipboard]::SetText($copiedBefore) }

Stop-Process -Id $form.Id -ErrorAction SilentlyContinue
Get-TestLamhix | Stop-Process -Force
if ($script:fails) { exit 1 }
