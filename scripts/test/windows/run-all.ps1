# Every check in one go, on Windows. Run from the repository root:
#   powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-all.ps1
# Static checks, the release build, all visual cases and the key-press checks (in their own
# test window). Writes target\test-report.md. Exit code 1 if anything failed.
param([switch]$SkipInteractive)
$Root = (Resolve-Path "$PSScriptRoot\..\..\..").Path
Set-Location $Root
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$Root\target" }
$out = "$Root\target\test-shots"
New-Item -ItemType Directory -Force $out | Out-Null
$steps = @(); $failed = $false
# Step logs in UTF-8 (Windows PowerShell's redirection writes UTF-16 otherwise).
$PSDefaultParameterValues['Out-File:Encoding'] = 'utf8'
# Native programs' error output is plain text in the logs, not PowerShell error records.
$ErrorActionPreference = 'Continue'


function Step([string]$Name, [scriptblock]$Command) {
    $logfile = "$out\step-$($Name -replace ' ', '-').log"
    Write-Host -NoNewline "> $Name... "
    & $Command *> $logfile
    if ($LASTEXITCODE -eq 0) { Write-Host "ok"; $script:steps += "| $Name | ✅ | |" }
    else {
        Write-Host "FAILED"; $script:failed = $true
        $last = (Get-Content $logfile -Tail 1) -replace '\|', '/'
        $script:steps += "| $Name | ❌ | ``$last`` (see target\test-shots\$(Split-Path $logfile -Leaf)) |"
    }
}

Step "format" { cargo fmt --all --check }
Step "clippy" { cargo clippy --workspace --all-targets -- -D warnings }
Step "core tests" { cargo test -p lamhix-core }
Step "link tests" { cargo test -p lamhix-link }
Step "extension tests" { cargo test -p lamhix-js }
Step "release tests" { cargo test -p release -p sign-release }
Step "app tests" { cargo test -p lamhix }
Step "release build" { cargo build --release -p lamhix }
# Python runs the store's extensions without the window, and puts them where the pictures
# need them. (Windows has a "python" that only opens the Microsoft Store.)
Remove-Item -Recurse -Force "$out\store" -ErrorAction SilentlyContinue
if ((python --version 2>$null) -match "^Python 3") {
    Step "store extensions" { python "$Root\scripts\test\unix\store.py" "$target\release\lamhix.exe" "$out\store" }
}
Step "visual cases" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-visual.ps1" -Out $out }
if (-not $SkipInteractive) {
    Step "key-press checks" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-interactive.ps1" -Out $out }
    Step "hotkeys" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-hotkeys.ps1" -Out $out }
    Step "screen text" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-screentext.ps1" -Out $out }
    Step "transfer" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-transfer.ps1" -Out $out }
    Step "app actions" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-apps.ps1" -Out $out }
    Step "placing windows" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-windows.ps1" -Out $out }
    Step "undo" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-undo.ps1" -Out $out }
    Step "tasks" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-tasks.ps1" -Out $out }
    Step "settings" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-settings.ps1" -Out $out }
    Step "converting files" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-convert.ps1" -Out $out }
    Step "workspaces" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-workspace.ps1" -Out $out }
    Step "welcome tour" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-welcome.ps1" -Out $out }
    Step "clipboard" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-clipboard.ps1" -Out $out }
    if ((python --version 2>$null) -match "^Python 3") {
        Step "what's new" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-news.ps1" -Out $out }
        Step "ask the AI" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-ai.ps1" -Out $out }
    }
    Step "devices" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-devices.ps1" -Out $out }
    Step "snippet keywords" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-expand.ps1" }
    # Without Inno Setup there is no installer to build.
    if ($env:ISCC -or (Test-Path "${env:ProgramFiles(x86)}\Inno Setup 6") -or (Test-Path "$env:LOCALAPPDATA\Programs\Inno Setup 6")) {
        Step "installer" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-installer.ps1" -Out $out }
    }
}

$report = @("# Lamhix test report", "",
    "- When: $(Get-Date -Format 'yyyy-MM-dd HH:mm')",
    "- Machine: Windows $([Environment]::OSVersion.Version)",
    "- Commit: $(git log -1 --format='%h %s')", "",
    "## Steps", "", "| Step | Result | Details |", "|---|---|---|") + $steps
if (Test-Path "$out\results.tsv") {
    $report += @("", "## Cases", "",
        "OK and FAIL are checked automatically; LOOK means compare the screenshot with the expectation by eye.", "",
        "| Case | Result | Wanted | First results |", "|---|---|---|---|")
    foreach ($row in Get-Content -Encoding utf8 "$out\results.tsv" | Select-Object -Skip 1) {
        $id, $status, $want, $got = $row -split "`t", 4
        $mark = switch ($status) { "OK" { "✅" } "FAIL" { "❌" } default { "👀" } }
        $report += "| [$id](test-shots/$id.png) | $mark $status | $want | $($got -replace '\|', '/') |"
    }
}
if (Test-Path "$out\step-key-press-checks.log") {
    $report += @("", "## Key presses", "", '```') + (Get-Content "$out\step-key-press-checks.log" | Where-Object { $_ -match "^(OK|FAIL)" }) + '```'
}
$report += @("", "## Log", "", '```') +
    (Select-String -Path "$out\lamhix.log" -Pattern "apps from cache|scanned|icons in|bookmarks|indexed|exchange rates|first frame" |
        Select-Object -Last 12 | ForEach-Object { $_.Line -replace '^\[[^\]]*\] ', '' }) + '```'
$report | Set-Content -Encoding utf8 "$Root\target\test-report.md"
Write-Output "Report: target\test-report.md"
if ($failed) { exit 1 }
