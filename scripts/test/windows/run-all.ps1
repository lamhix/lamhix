param([switch]$SkipInteractive)
$Root = (Resolve-Path "$PSScriptRoot\..\..\..").Path
Set-Location $Root
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$Root\target" }
$out = "$Root\target\test-shots"
New-Item -ItemType Directory -Force $out | Out-Null
$steps = @(); $failed = $false
$PSDefaultParameterValues['Out-File:Encoding'] = 'utf8'
$ErrorActionPreference = 'Continue'

function Step([string]$Name, [scriptblock]$Command) {
    $logfile = "$out\step-$($Name -replace ' ', '-').log"
    Write-Host -NoNewline "> $Name... "
    & $Command *> $logfile
    if ($LASTEXITCODE -eq 0) { Write-Host "ok"; $script:steps += "| $Name | ✅ | |" }
    else {
        Write-Host "FAILED"; $script:failed = $true
        $why = Get-Content $logfile | Where-Object { $_ -match "^FAIL" } | Select-Object -First 1
        if (-not $why) { $why = Get-Content $logfile -Tail 1 }
        $last = $why -replace '\|', '/'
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
Get-ChildItem $out -Include *.png, step-part-*.log, results.tsv -File -Recurse | Remove-Item
if (Test-Path "$out\store") { Remove-Item -Recurse -Force "$out\store" }
if ((python --version 2>$null) -match "^Python 3") {
    Step "store extensions" { python "$Root\scripts\test\unix\store.py" "$target\release\lamhix.exe" "$out\store" }
}
$parts = @()
foreach ($line in Get-Content -Encoding utf8 "$Root\scripts\test\parts.tsv") {
    $id, $title = $line -split "`t"
    if (Test-Path "$PSScriptRoot\run-$id.ps1") { $parts += [pscustomobject]@{ Id = $id; Title = $title } }
}
$env:LAMHIX_TEST_RUN = "$PID"
foreach ($part in $parts) {
    if ($SkipInteractive -and $part.Id -ne "visual") { continue }
    Step "part $($part.Id)" { powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\run-$($part.Id).ps1" -Out $out }
}
Get-Process lamhix -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Resolve-Path "$target\release\lamhix.exe").Path } | Stop-Process -Force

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
foreach ($part in $parts) {
    $lines = Get-Content "$out\step-part-$($part.Id).log" -ErrorAction SilentlyContinue | Where-Object { $_ -match "^(OK|FAIL|LOOK|SKIP|STOP) " }
    if ($lines) { $report += @("", "## $($part.Title)", "", '```') + $lines + '```' }
}
$report += @("", "## Log", "", '```') +
    (Select-String -Path "$out\lamhix-start.log" -Pattern "apps from cache|scanned|icons in|bookmarks|indexed|exchange rates|first frame" |
        Select-Object -Last 12 | ForEach-Object { $_.Line -replace '^\[[^\]]*\] ', '' }) + '```'
$report | Set-Content -Encoding utf8 "$Root\target\test-report.md"
Write-Output "Report: target\test-report.md"
if ($failed) { exit 1 }
