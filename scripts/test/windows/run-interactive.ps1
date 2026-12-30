param([string]$Exe = "", [string]$Out = "", [switch]$StoreOnly)
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix-interactive.log"
$state = "$Out\testform.txt"
Remove-Item $state -ErrorAction SilentlyContinue
Remove-Item "$env:APPDATA\lamhix-test\frecency.json" -ErrorAction SilentlyContinue
Start-Lamhix $Exe $log
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}

function Get-TestWindow {
    for ($i = 0; $i -lt 20; $i++) {
        $line = Get-Content $state -TotalCount 1 -ErrorAction SilentlyContinue
        if ($line -match "^-?\d+,-?\d+,\d+,\d+$") { return $line -split "," }
        Start-Sleep -Milliseconds 50
    }
}

if (-not $StoreOnly) {
    $form = Start-Process powershell -PassThru -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\testform.ps1`" -Out `"$state`""
    for ($i = 0; $i -lt 20 -and -not (Test-Path $state); $i++) { Start-Sleep -Milliseconds 500 }
    $handle = (Get-Process -Id $form.Id).MainWindowHandle
    [LamhixTestWin]::SetForegroundWindow($handle) | Out-Null; Start-Sleep -Milliseconds 300
    if ([LamhixTestWin]::GetForegroundWindow() -ne $handle) { throw "The test window is not in front; stopping before any key is pressed." }
    Send-Lamhix $Exe "sig" "{ENTER}"; Start-Sleep 1
    $text = (Get-Content $state | Select-Object -Skip 1) -join " "
    Result "snippet paste" ($text -like "Best regards,*Sam*") $text

    $wa = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    Send-Lamhix $Exe "left half" "{ENTER}"; Start-Sleep 1
    $b = Get-TestWindow
    $left = [int]$b[0]; $width = [int]$b[2]
    Result "left half" ([math]::Abs(($left + $width) - ($wa.X + $wa.Width / 2)) -le 10) "rect $($b -join ',') work area $($wa.Width)x$($wa.Height)"
    Send-Lamhix $Exe "center third" "{ENTER}"; Start-Sleep 1
    $b = Get-TestWindow
    Result "center third" ([math]::Abs([int]$b[0] - $wa.Width / 3) -le 10) "rect $($b -join ',')"

    Send-Lamhix $Exe "w lamhix test" "^k"
    Save-LamhixWindow "$Out\interactive-panel.png"
    Send-LamhixKeys "{DOWN}{ENTER}"; Start-Sleep 1.5
    Result "close from panel" (-not (Get-Process -Id $form.Id -ErrorAction SilentlyContinue)) "Ctrl+K, Close window"
    & $Exe hide

    Send-Lamhix $Exe "timer 3s" "{ENTER}"; Start-Sleep 5
    Result "timer" ([bool](Select-String -Path $log -Pattern "timer \d+ done" -Quiet)) "a notification should have appeared"

    foreach ($case in @("{TAB}", "lock scr", "lock screen"), @("{RIGHT}", "sle", "sleep")) {
        Send-Lamhix $Exe $case[1] ""; Save-LamhixWindow "$Out\interactive-completion-$($case[2]).png"
        Send-LamhixKeys $case[0]; Start-Sleep -Milliseconds 600
        $whole = Select-String -Path $log -Pattern "results for `"$($case[2])`"" -Quiet
        Result "completion, $($case[0])" ([bool]$whole) "`"$($case[1])`" became `"$($case[2])`""
        & $Exe hide
    }

    Send-Lamhix $Exe "calculator" "^k{UP}{UP}{UP}{UP}{ENTER}"; & $Exe hide; Start-Sleep -Milliseconds 400
    Send-Lamhix $Exe "" ""; Save-LamhixWindow "$Out\interactive-pinned.png"; & $Exe hide
    Send-Lamhix $Exe "calculator" "^k{UP}{UP}{UP}{UP}{ENTER}"; & $Exe hide
    $pins = Select-String -Path $log -Pattern "^\S+ INFO  lamhix::launcher[\w:]*\] (pinned|unpinned)" | ForEach-Object { $_.Matches[0].Groups[1].Value }
    Result "pin, unpin" (($pins -join ",") -eq "pinned,unpinned") "interactive-pinned.png shows Calculator first with a star"
    Send-Lamhix $Exe "" "^,"; Send-LamhixKeys "add a snippet{ENTER}"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400
    Send-LamhixKeys "tst{TAB}Hello from settings{ENTER}"; Start-Sleep -Milliseconds 600
    Save-LamhixWindow "$Out\interactive-settings.png"
    Send-LamhixKeys "{ESC}"; & $Exe hide
    $saved = Select-String -Path $script:TestSettings -Pattern '^tst = "Hello from settings"' -Quiet
    Result "settings screen" $saved "a snippet added there is in settings.toml; interactive-settings.png shows it"
    Send-Lamhix $Exe "" "^,"; Send-LamhixKeys "night mode"; Start-Sleep -Milliseconds 500
    Save-LamhixWindow "$Out\interactive-find-setting.png"
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
    $found = Select-String -Path $log -Pattern 'found "Theme" in Appearance' -Quiet
    if ($found) { Send-LamhixKeys "{ENTER}{DOWN}{ENTER}"; Start-Sleep -Milliseconds 500 }
    & $Exe hide
    $saved = Select-String -Path $script:TestSettings -Pattern '^theme = "dark"' -Quiet
    Result "find a setting" ([bool]($found -and $saved)) "`"night mode`" goes to the theme, and Enter changes it"
    function Get-Top { $at = Select-String -Path $log -Pattern "window at \S+ (\S+)" | Select-Object -Last 1; [double]$at.Matches[0].Groups[1].Value }
    Send-Lamhix $Exe "" ""
    $all = New-Object LamhixTestWin+R; $inside = New-Object LamhixTestWin+R; $front = [LamhixTestWin]::GetForegroundWindow()
    [LamhixTestWin]::GetWindowRect($front, [ref]$all) | Out-Null; [LamhixTestWin]::GetClientRect($front, [ref]$inside) | Out-Null
    & $Exe hide
    $outside = "$($all.Rt - $all.L)x$($all.B - $all.T)"
    Result "no frame around the window" ($outside -eq "$($inside.Rt)x$($inside.B)") "$outside outside, $($inside.Rt)x$($inside.B) inside"
    Send-Lamhix $Exe "" ""; $usual = Get-Top; & $Exe hide
    Send-Lamhix $Exe "" "^,"; Send-LamhixKeys "place on the screen{ENTER}"
    Send-LamhixKeys "{ENTER}{UP 21}{LEFT 21}"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\interactive-place.png"
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500; & $Exe hide
    $saved = @(Select-String -Path $script:TestSettings -Pattern '^open_at = 100', '^open_across = 0').Count -eq 2
    Send-Lamhix $Exe "" ""; $top = Get-Top; & $Exe hide
    $area = [System.Windows.Forms.Screen]::PrimaryScreen
    Result "place, in the top left corner" ($saved -and $top -lt $usual -and $top -le $area.WorkingArea.Y + 8) "from $usual to $top"
    Send-Lamhix $Exe "" "^,"; Send-LamhixKeys "place on the screen{ENTER}"; Send-LamhixKeys "{BACKSPACE}"; Start-Sleep -Milliseconds 500; & $Exe hide
    $saved = Select-String -Path $script:TestSettings -Pattern '^open_a' -Quiet
    Send-Lamhix $Exe "" ""; $top = Get-Top; & $Exe hide
    Result "place, the usual" (-not $saved -and $top -eq $usual) "back to $top"
    Send-Lamhix $Exe "greet Sam" "{ENTER}"; Start-Sleep 3
    Save-LamhixWindow "$Out\interactive-script.png"
    Send-LamhixKeys "{ESC}"; & $Exe hide
    $line = Select-String -Path $log -Pattern "script output: (.*)" | Select-Object -Last 1
    $said = if ($line) { $line.Matches[0].Groups[1].Value } else { "nothing" }
    $late = "$Root\target\scripts\late.ps1"
    [IO.File]::WriteAllText($late, [IO.File]::ReadAllText("$Root\scripts\test\scripts\greet.ps1").Replace("Test Greeting", "Late Arrival"), (New-Object Text.UTF8Encoding $true))
    Send-Lamhix $Exe "late arrival" ""; & $Exe hide; Remove-Item $late
    $found = Select-String -Path $log -Pattern 'results for "late arrival": Late Arrival' -Quiet
    Result "a new script" ([bool]$found) "found without starting Lamhix again"
    Result "script command" ($said -eq "Hello, Sam!") "output: $said; interactive-script.png shows it and مرحبا"
}
$notes = "$Root\target\extensions\notes"
Send-Lamhix $Exe "store notes" "{ENTER}"; Start-Sleep 1
Result "store, install" (Test-Path "$notes\icon.svg") "Notes is in the extensions folder"
Send-Lamhix $Exe "note from the test" ""; Start-Sleep 1.5
Send-LamhixKeys "{ENTER}"; Start-Sleep 1
Save-LamhixWindow "$Out\interactive-note.png"
$kept = (Test-Path "$notes\storage.json") -and ([IO.File]::ReadAllText("$notes\storage.json") -match "from the test")
Result "store, use" $kept "a note was written down"
Send-Lamhix $Exe "store notes" "^k{DOWN}{ENTER}"; Start-Sleep 1
Result "store, remove" (-not (Test-Path "$notes\extension.toml") -and (Test-Path "$notes\storage.json")) "it is gone and what it saved stayed"
& $Exe hide
& $Exe "lamhix://store/weather"; Start-Sleep 1.5
$asked = Select-String -Path $log -Pattern 'results for "store weather"' -Quiet
Result "store, link" ($asked -and -not (Test-Path "$Root\target\extensions\weather")) "it shows Weather and installs nothing"
& $Exe hide
Get-TestLamhix | Stop-Process -Force
if ($script:fails) { exit 1 }
