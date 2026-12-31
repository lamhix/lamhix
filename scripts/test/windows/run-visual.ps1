param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "visual"
$script:results = @("id`tstatus`twant`tgot"); $script:checked = 0
function Test-Cases([string]$File, [double]$Seconds) {
    foreach ($line in Get-Content -Encoding utf8 $File) {
        if (-not $line -or $line.StartsWith("#")) { continue }
        $id, $query, $want, $check = $line -split "`t", 4
        Open-Lamhix $query ""
        [void](Wait-For { $script:got = Get-Rows $query; $script:got -and (-not $check -or ($script:got -split " \| ")[0].ToLower().Contains($check.ToLower())) } $Seconds)
        Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\$id.png"
        $first = ($script:got -split " \| ")[0]; $status = "LOOK"
        if ($check) {
            $script:checked++; $status = "OK"
            if (-not $first.ToLower().Contains($check.ToLower())) { $status = "FAIL"; Result $id $false "wanted '$check', first result '$first'" }
        }
        $script:results += "$id`t$status`t$check`t$script:got"
        "{0,-18} {1}" -f $id, $want | Add-Content -Encoding utf8 "$Out\expectations.txt"
    }
}
if (Test-Path "$Out\expectations.txt") { Remove-Item "$Out\expectations.txt" }
Test-Cases "$Root\scripts\test\cases.tsv" 3
if (Test-Path "$Out\store") {
    Hide-Lamhix; Copy-Item "$Out\store\*" "$Root\target\extensions" -Recurse -Force
    Test-Cases "$Root\scripts\test\cases-store.tsv" 10
}
$script:results | Set-Content -Encoding utf8 "$Out\results.tsv"
"Checks: $($script:checked - $script:fails) of $script:checked passed. Screenshots in $Out; compare each with expectations.txt."
Stop-Part
