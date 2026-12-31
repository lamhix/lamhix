param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "keys"
Start-Form
Open-Lamhix "" ""; $open = Test-LamhixInFront; Focus-Form
Result "another window" ($open -and -not (Get-TestLamhix | Where-Object { $_.MainWindowHandle -ne 0 })) "going to it hides Lamhix"
Open-Lamhix "sig" "{ENTER}"; Start-Sleep 1
Result "snippet paste" ((Get-FormText) -like "Best regards,*Sam*") (Get-FormText)
Open-Lamhix "w lamhix test" "^k"; Save-LamhixWindow "$Out\keys-panel.png"
Send-LamhixKeys "{DOWN}{ENTER}"
Result "close from panel" (Wait-For { $script:form.HasExited } 5) "Ctrl+K, Close window"

foreach ($case in @("{TAB}", "lock scr", "lock screen"), @("{RIGHT}", "sle", "sleep")) {
    Open-Lamhix $case[1] ""; Save-LamhixWindow "$Out\keys-completion-$($case[2]).png"
    Send-LamhixKeys $case[0]
    Result "completion, $($case[0])" (Wait-For { Get-Rows $case[2] } 3) "`"$($case[1])`" became `"$($case[2])`""
}
Open-Lamhix "toggle mute" "^k{UP 3}{ENTER}"
Open-Lamhix "" ""; Save-LamhixWindow "$Out\keys-pinned.png"
Open-Lamhix "toggle mute" "^k{UP 3}{ENTER}"
$pins = [regex]::Matches((Read-Log), "\] (pinned|unpinned) ") | ForEach-Object { $_.Groups[1].Value }
Result "pin, unpin" (($pins -join ",") -eq "pinned,unpinned") "keys-pinned.png shows Toggle Mute first with a star"

Open-Lamhix "greet Sam" "{ENTER}"
Result "script command" (Wait-For { Test-Log "script output: Hello, Sam!$" } 8) "keys-script.png shows Hello, Sam! and a line in Arabic"
Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\keys-script.png"; Send-LamhixKeys "{ESC}"
$late = "$Root\target\scripts\late.ps1"
[IO.File]::WriteAllText($late, [IO.File]::ReadAllText("$Root\scripts\test\scripts\greet.ps1").Replace("Test Greeting", "Late Arrival"), (New-Object Text.UTF8Encoding $true))
Open-Lamhix "late arrival" ""
Result "a new script" ((Get-Rows "late arrival").StartsWith("Late Arrival")) "found without starting Lamhix again"
Remove-Item $late

Open-Lamhix "timer 3s" "{ENTER}"
Result "timer" (Wait-For { Test-Log "timer \d+ done" } 8) "a notification should have appeared"

$port = 18765
$server = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList "-NoProfile -Command `"`$kept = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, $port); `$kept.Start(); Start-Sleep 120`""
[void](Wait-For { Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue })
Open-Lamhix "port $port" ""; Start-Sleep -Milliseconds 500; Save-LamhixWindow "$Out\keys-port.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400; $asked = -not $server.HasExited
Send-LamhixKeys "{ENTER}"
Result "end a program" ($asked -and (Wait-For { $server.HasExited } 4)) "port $port, after a second Enter"
Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
Stop-Part
