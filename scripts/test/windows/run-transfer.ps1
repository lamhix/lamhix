# Export Settings and Import Settings: saves the test settings to a file through the save
# dialog, changes them as if on another computer, brings the file back in, and checks what
# came, what stayed and what was backed up. Takes about 25 seconds.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-transfer.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$file = "$Root\target\test-transfer.lamhix"
$backups = "$Root\target\backups"
Remove-Item $file -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force $backups -ErrorAction SilentlyContinue
Start-Lamhix $Exe "$Out\lamhix-transfer.log"
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
# The dialogs start with the file's name selected.
function Pick-File([string]$Command) {
    Send-Lamhix $Exe $Command "{ENTER}"; Start-Sleep -Milliseconds 1800
    Send-LamhixKeys $file; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1200
}
$utf8 = New-Object Text.UTF8Encoding $false
$before = [IO.File]::ReadAllText($script:TestSettings)

Pick-File "export settings"
Save-LamhixWindow "$Out\transfer-exported.png"
$saved = Test-Path $file
$bundle = if ($saved) { [IO.File]::ReadAllText($file) | ConvertFrom-Json }
Result "export" ($saved -and $bundle.settings -and @($bundle.files.PSObject.Properties.Name -like "scripts/*").Count -gt 0) "transfer-exported.png lists what is in the file"
& $Exe hide

# "Another computer": other settings, one script of its own and one that differs.
$script = (Get-ChildItem "$Root\target\scripts" -Filter *.ps1 | Select-Object -First 1).FullName
$original = [IO.File]::ReadAllText($script)
[IO.File]::WriteAllText($script, "echo changed", $utf8)
[IO.File]::WriteAllText("$Root\target\scripts\own.ps1", "echo own", $utf8)
[IO.File]::WriteAllText($script:TestSettings, "hotkey = `"Ctrl+Alt+Shift+F11`"`naccent = `"rose`"`n[snippets]`nzqown = `"stays`"`n", $utf8)
Send-Lamhix $Exe "" ""; & $Exe hide

Pick-File "import settings"
Save-LamhixWindow "$Out\transfer-import.png"
$untouched = [IO.File]::ReadAllText($script:TestSettings) -match "rose"
Result "asks first" $untouched "transfer-import.png shows what is in it"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 800
Save-LamhixWindow "$Out\transfer-imported.png"
$now = [IO.File]::ReadAllText($script:TestSettings)
$names = [regex]::Matches($before, '(?m)^\s*"?([\w-]+)"?\s*=') | ForEach-Object { $_.Groups[1].Value }
$gone = @($names | Where-Object { $now -notmatch [regex]::Escape($_) })
Result "settings came" ($names.Count -gt 3 -and $gone.Count -eq 0) "$($names.Count) names, missing: $($gone -join ', ')"
Result "others stay" ($now -match "zqown" -and (Test-Path "$Root\target\scripts\own.ps1")) "a snippet and a script only this one had"
Result "script came" ([IO.File]::ReadAllText($script) -ceq $original) (Split-Path $script -Leaf)
$old = Get-ChildItem -Recurse -File $backups -ErrorAction SilentlyContinue
Result "backup" (@($old | Where-Object { [IO.File]::ReadAllText($_.FullName) -match "rose|echo changed" }).Count -eq 2) (($old | ForEach-Object Name) -join ", ")

Pick-File "import settings"
Send-LamhixKeys "{ESC}"
Send-Lamhix $Exe "2+2" ""
Result "works after" (Test-LamhixInFront) ""
Get-TestLamhix | Stop-Process -Force
if ($script:fails) { exit 1 }
