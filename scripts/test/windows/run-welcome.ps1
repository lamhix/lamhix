param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "welcome"
$seen = "$env:APPDATA\lamhix-test-welcome"
if (Test-Path $seen) { Remove-Item -Recurse -Force $seen }
$own = "$Root\target\welcome-settings.toml"
[IO.File]::WriteAllText($own, (Get-Settings).Replace("F11", "F9"), $utf8)
$tour = "$Out\lamhix-tour.log"; $news = "$Out\lamhix-news.log"
Hide-Lamhix; Use-Copy (Copy-Another) "test-welcome" $own "^%+{F9}"
$env:LAMHIX_WELCOME = "1"

function Click-At([double]$X, [double]$Y) {
    $r = New-Object LamhixTestWin+R
    [LamhixTestWin]::GetWindowRect([LamhixTestWin]::GetForegroundWindow(), [ref]$r) | Out-Null
    Click-Lamhix ([int](($r.Rt - $r.L) * $X)) ([int](($r.B - $r.T) * $Y))
}

Start-Lamhix $tour "Tour"
Send-Keys "^%+{F9}"
if (-not (Test-LamhixInFront)) { Send-Keys "^%+{F9}" }
Save-LamhixWindow "$Out\welcome-first.png"
Send-LamhixKeys "{ENTER}"
Save-LamhixWindow "$Out\welcome-keys.png"
Result "ready hotkeys" ((Test-Settings '"mode:clipboard" = "Alt+Super+V"') -and (Test-Settings '"cmd:aiscreen" = "Alt+Super+A"') -and (Test-Settings 'mouse_keys = "Ctrl+Alt"')) "welcome-keys.png shows them"
Click-At 0.88 0.425
Save-LamhixWindow "$Out\welcome-press.png"
Send-LamhixKeys "^%+{F9}"
Save-LamhixWindow "$Out\welcome-taken.png"
Result "taken by Lamhix" (-not (Test-Settings '"mode:clipboard" = "Ctrl+Alt+Shift+F9"')) "welcome-taken.png says so"
Send-LamhixKeys "^%+{F10}"
Save-LamhixWindow "$Out\welcome-set.png"
Result "set in the tour" (Test-Settings '"mode:clipboard" = "Ctrl+Alt+Shift+F10"') "saved as soon as it is pressed"
Start-Sleep -Milliseconds 900
Send-Keys "^%+{F10}"
Save-LamhixWindow "$Out\welcome-used.png"
$used = (Read-Log $tour) -match "(?m)hotkey for mode:clipboard$"
Result "used right away" ($used -and (Test-LamhixInFront)) "welcome-used.png shows the history, and the way back to the tour"
Result "tour not again" (Select-String -Path "$seen\welcome.json" -Pattern '"tour": true' -Quiet) "left to use Lamhix: the next start doesn't show it"
Hide-Lamhix; Stop-Lamhix

if ($python = Find-Python) {
    $port = 18767
    $server = Start-Process $python -PassThru -WindowStyle Hidden -ArgumentList "`"$Root\scripts\test\release.py`" $port"
    Wait-Port $port
    $env:LAMHIX_UPDATE_API = "http://127.0.0.1:$port"
    [IO.File]::WriteAllText("$seen\welcome.json", '{"tour": true, "version": "0.1.0"}')
    Start-Lamhix $news "News"
    Send-Keys "^%+{F9}"; Save-LamhixWindow "$Out\welcome-news.png"
    $shown = (Read-Log $news) -match "what's new in .*: [1-9]\d* notes"
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 300
    $read = (Read-Log $news) -match "what's new in .* read" -and -not (Select-String -Path "$seen\welcome.json" -Pattern '"0.1.0"' -Quiet)
    Result "what's new" ($shown -and $read) "after an update, once: welcome-news.png"
    Send-LamhixKeys "check for updates"; Start-Sleep -Milliseconds 600
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500; Save-LamhixWindow "$Out\update.png"
    $log = Read-Log $news; $found = ([regex]::Matches($log, "update: 99\.0\.0 is out")).Count
    Result "updates" ($found -ge 2 -and $log -match "updates opened") "found at the start, and again when asked: update.png"
    Hide-Lamhix; Stop-Lamhix
    Stop-Process -Id $server.Id -Force
}
Stop-Part
