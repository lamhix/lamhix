# Hotkeys and short names of single results: set from the action panel, used in another
# app, turned down when taken, and shown in the settings. Uses its own test window, and
# presses keys only while that window or the test copy is in front (about 40 seconds).
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-hotkeys.ps1
param([string]$Exe = "", [string]$Out = "")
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
function Form-Text { ((Get-Content $state -Encoding UTF8 | Select-Object -Skip 1) -join " ").Trim() }
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Settings-Have([string]$Line) { (Get-Content $script:TestSettings -Encoding UTF8) -contains $Line }
function Last-Results { (Select-String -Path $log -Pattern "results for .*" | Select-Object -Last 1).Matches[0].Value }
Focus-Form

# The last two actions are "Set hotkey..." and "Set short name...".
Send-Lamhix $Exe "sig" "^k{UP}{UP}{ENTER}"
Save-LamhixWindow "$Out\hotkeys-record.png"
Send-LamhixKeys "^%+{F10}"; Start-Sleep -Milliseconds 400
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

Send-Lamhix $Exe "stamp" "^k{UP}{ENTER}"
Send-LamhixKeys "qq"
Save-LamhixWindow "$Out\hotkeys-name.png"
Send-LamhixKeys "{ENTER}"
Send-Lamhix $Exe "qq" ""
Result "short name" ((Settings-Have '"snippet:stamp" = "qq"') -and (Last-Results) -match 'results for "qq": stamp') (Last-Results)
& $Exe hide

# Settings: the Hotkeys section, one right of General; its suggestion is the last row.
Send-Lamhix $Exe "" "^,{RIGHT}{UP}{ENTER}"
Send-LamhixKeys "^%+{F9}"; Start-Sleep -Milliseconds 300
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
$b = (Get-Content $state -TotalCount 1) -split ","
$wa = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
Result "window layout" ([math]::Abs(([int]$b[0] + [int]$b[2]) - ($wa.X + $wa.Width / 2)) -le 10) "rect $($b -join ',')"

Stop-Process -Id $form.Id -ErrorAction SilentlyContinue
Get-TestLamhix | Stop-Process -Force
if ($script:fails) { exit 1 }
