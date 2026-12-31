param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
$file = "$Root\target\test-transfer.lamhix"
$backups = "$Root\target\backups"
Remove-Item $file -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force $backups -ErrorAction SilentlyContinue
Start-Part "transfer"
function Pick-File([string]$Command) {
    Open-Lamhix $Command "{ENTER}"; Start-Sleep -Milliseconds 1800
    Send-LamhixKeys $file; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1200
}
$before = (Get-Settings)

Pick-File "export settings"
Save-LamhixWindow "$Out\transfer-exported.png"
$saved = Test-Path $file
$bundle = if ($saved) { [IO.File]::ReadAllText($file) | ConvertFrom-Json }
Result "export" ($saved -and $bundle.settings -and @($bundle.files.PSObject.Properties.Name -like "scripts/*").Count -gt 0) "transfer-exported.png lists what is in the file"
Hide-Lamhix

$script = (Get-ChildItem "$Root\target\scripts" -Filter *.ps1 | Select-Object -First 1).FullName
$original = [IO.File]::ReadAllText($script)
[IO.File]::WriteAllText($script, "echo changed", $utf8)
[IO.File]::WriteAllText("$Root\target\scripts\own.ps1", "echo own", $utf8)
Save-Settings ("hotkey = `"Ctrl+Alt+Shift+F11`"`naccent = `"rose`"`n[snippets]`nzqown = `"stays`"`n")
Open-Lamhix "" ""; Hide-Lamhix

Pick-File "import settings"
Save-LamhixWindow "$Out\transfer-import.png"
$untouched = (Get-Settings) -match "rose"
Result "asks first" $untouched "transfer-import.png shows what is in it"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 800
Save-LamhixWindow "$Out\transfer-imported.png"
$now = (Get-Settings)
$names = [regex]::Matches($before, '(?m)^\s*"?([\w-]+)"?\s*=') | ForEach-Object { $_.Groups[1].Value }
$gone = @($names | Where-Object { $now -notmatch [regex]::Escape($_) })
Result "settings came" ($names.Count -gt 3 -and $gone.Count -eq 0) "$($names.Count) names, missing: $($gone -join ', ')"
Result "others stay" ($now -match "zqown" -and (Test-Path "$Root\target\scripts\own.ps1")) "a snippet and a script only this one had"
Result "script came" ([IO.File]::ReadAllText($script) -ceq $original) (Split-Path $script -Leaf)
$old = Get-ChildItem -Recurse -File $backups -ErrorAction SilentlyContinue
Result "backup" (@($old | Where-Object { [IO.File]::ReadAllText($_.FullName) -match "rose|echo changed" }).Count -eq 2) (($old | ForEach-Object Name) -join ", ")

Pick-File "import settings"
Send-LamhixKeys "{ESC}"
Open-Lamhix "2+2" ""
Result "works after" (Test-LamhixInFront) ""
Stop-Part
