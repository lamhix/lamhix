# Types every query in scripts\test\cases.tsv into Lamhix and saves a screenshot of each, then
# those of cases-store.tsv with the extensions of the store installed (store.py puts them in
# <Out>\store).
# Usage (from the repository root, after cargo build --release -p lamhix):
#   powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-visual.ps1
# Output: target\test-shots\<id>.png, expectations.txt, results.tsv (the automatic checks)
# and lamhix.log. Runs its own copy beside yours. Exit code 1 if a check failed.
# -StoreOnly types only the cases of the store.
param([string]$Exe = "", [string]$Out = "", [switch]$StoreOnly)
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix.log"
$expect = @()
$results = @("id`tstatus`twant`tgot")
$failed = 0
# What to type, how often to look for its results (0.3 s apart), and the log to look in.
$runs = @()
if (-not $StoreOnly) { $runs += @{ Cases = "$Root\scripts\test\cases.tsv"; Tries = 10; Log = $log } }
if (Test-Path "$Out\store") { $runs += @{ Cases = "$Root\scripts\test\cases-store.tsv"; Tries = 35; Log = "$Out\lamhix-store.log" } }
elseif ($StoreOnly) { throw "No $Out\store: run scripts\test\unix\store.py first." }
foreach ($run in $runs) {
$more = if ($run.Log -ne $log) { "$Out\store" } else { "" }
Start-Lamhix $Exe $run.Log $more
foreach ($line in Get-Content -Encoding utf8 $run.Cases) {
    if (-not $line -or $line.StartsWith("#")) { continue }
    $id, $query, $want, $check = $line -split "`t", 4
    Send-Lamhix $Exe $query ""
    Save-LamhixWindow "$Out\$id.png"
    # The first titles, from the debug line Lamhix logs for this exact query.
    $marker = "results for `"$query`": "
    # Extensions answer a moment later (their program starts first): wait up to 3 s, or
    # 10 for those that ask a service on the internet.
    for ($try = 0; $try -lt $run.Tries; $try++) {
        $got = (Get-Content -Encoding utf8 $run.Log | Where-Object { $_.Contains($marker) } | Select-Object -Last 1)
        $got = if ($got) { $got.Substring($got.IndexOf($marker) + $marker.Length) } else { "" }
        $first = ($got -split " \| ")[0]
        if (-not $check -or $first.ToLower().Contains($check.ToLower())) { break }
        Start-Sleep -Milliseconds 300
    }
    if ($try -gt 0) { Save-LamhixWindow "$Out\$id.png" }
    $status = if (-not $check) { "LOOK" } elseif ($first.ToLower().Contains($check.ToLower())) { "OK" } else { $failed++; "FAIL" }
    $results += "$id`t$status`t$check`t$got"
    if ($status -eq "FAIL") { Write-Output ("FAIL {0,-18} wanted '{1}', first result '{2}'" -f $id, $check, $first) }
    & $Exe hide
    Start-Sleep -Milliseconds 200
    $expect += "{0,-18} {1}" -f $id, $want
}
}
$expect | Set-Content -Encoding utf8 "$Out\expectations.txt"
$results | Set-Content -Encoding utf8 "$Out\results.tsv"
$checked = ($results | Select-Object -Skip 1 | Where-Object { $_ -notmatch "`tLOOK`t" }).Count
Write-Output "Checks: $($checked - $failed) of $checked passed. Screenshots in $Out; compare each with expectations.txt."
Select-String -Path $runs[0].Log -Pattern "apps from cache|scanned|bookmarks|indexed|exchange rates|first frame" | Select-Object -Last 12 | ForEach-Object { $_.Line }
Get-TestLamhix | Stop-Process -Force
if ($failed) { exit 1 }
