# The welcome tour on a new install: change the hotkey that opens Lamhix, change the one that is
# ready for the clipboard history, and use it right away. A new data folder each time, removed at the end.
# Presses keys and clicks only while the test copy is in front (about 25 seconds).
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-welcome.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix-welcome.log"
$env:LAMHIX_INSTANCE = "test-welcome"
$env:LAMHIX_WELCOME = "1"
$data = "$env:APPDATA\lamhix-test-welcome"
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue

$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Settings-Have([string]$Line) { (Get-Content $script:TestSettings -Encoding UTF8) -contains $Line }
function Press([string]$Keys) { [System.Windows.Forms.SendKeys]::SendWait($Keys); Start-Sleep -Milliseconds 900 }
# Points are for a window of this size, whatever the display's scale.
function Click-At([double]$X, [double]$Y) {
    $r = New-Object LamhixTestWin+R
    [LamhixTestWin]::GetWindowRect([LamhixTestWin]::GetForegroundWindow(), [ref]$r) | Out-Null
    Click-Lamhix ([int](($r.Rt - $r.L) * $X)) ([int](($r.B - $r.T) * $Y))
}

Start-Lamhix $Exe $log
# It opened by itself, maybe behind: closed and opened again, it is in front.
Press "^%+{F11}"
if (-not (Test-LamhixInFront)) { Press "^%+{F11}" }
Save-LamhixWindow "$Out\welcome-first.png"
Send-LamhixKeys "{ENTER}"
Save-LamhixWindow "$Out\welcome-keys.png"
Result "ready hotkeys" ((Settings-Have '"mode:clipboard" = "Alt+Super+V"') -and (Settings-Have '"cmd:aiscreen" = "Alt+Super+A"') -and (Settings-Have 'mouse_keys = "Ctrl+Alt"')) "welcome-keys.png shows them"
Click-At 0.88 0.425
Save-LamhixWindow "$Out\welcome-press.png"
Send-LamhixKeys "^%+{F11}"
Save-LamhixWindow "$Out\welcome-taken.png"
Result "taken by Lamhix" (-not (Settings-Have '"mode:clipboard" = "Ctrl+Alt+Shift+F11"')) "welcome-taken.png says so"
Send-LamhixKeys "^%+{F10}"
Save-LamhixWindow "$Out\welcome-set.png"
Result "set in the tour" (Settings-Have '"mode:clipboard" = "Ctrl+Alt+Shift+F10"') "saved as soon as it is pressed"
Start-Sleep -Milliseconds 900
Press "^%+{F10}"
Save-LamhixWindow "$Out\welcome-used.png"
$used = Select-String -Path $log -Pattern "hotkey for mode:clipboard$" -Quiet
Result "used right away" ($used -and (Test-LamhixInFront)) "welcome-used.png shows the history, and the way back to the tour"
Result "tour not again" (Select-String -Path "$data\welcome.json" -Pattern '"tour": true' -Quiet) "left to use Lamhix: the next start doesn't show it"
& $Exe hide

Get-TestLamhix | Stop-Process -Force
Start-Sleep -Milliseconds 500
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
if ($script:fails) { exit 1 }
