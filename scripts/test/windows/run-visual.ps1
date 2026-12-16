# Types every query in scripts\test\cases.tsv into Lamhix and saves a screenshot of each.
# Usage (from the repository root, after cargo build --release -p lamhix):
#   powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-visual.ps1
# Output: target\test-shots\<id>.png, expectations.txt and lamhix.log. Stops a running Lamhix.
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix.log"
Start-Lamhix $Exe $log
$expect = @()
foreach ($line in Get-Content -Encoding utf8 "$Root\scripts\test\cases.tsv") {
    if (-not $line -or $line.StartsWith("#")) { continue }
    $id, $query, $want = $line -split "`t", 3
    Send-Lamhix $Exe $query ""
    Save-LamhixWindow "$Out\$id.png"
    & $Exe hide
    Start-Sleep -Milliseconds 200
    $expect += "{0,-18} {1}" -f $id, $want
}
$expect | Set-Content -Encoding utf8 "$Out\expectations.txt"
Write-Output "Screenshots in $Out; compare each with expectations.txt."
Select-String -Path $log -Pattern "apps from cache|scanned|bookmarks|indexed|exchange rates|first frame" | Select-Object -Last 12 | ForEach-Object { $_.Line }
