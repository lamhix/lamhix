# The clipboard history with images and files: copies one of each, then checks the list,
# pasting them back, pinning, and that deleting removes the image from the disk. Takes
# about 30 seconds and leaves the last text you copied on the clipboard.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-clipboard.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix-clipboard.log"
$Clip = [System.Windows.Forms.Clipboard]
$copiedBefore = $Clip::GetText()
# The test copy's own history, not yours.
$data = "$env:APPDATA\lamhix-test"
# Written empty instead of deleted: when a packaged app runs the checks, Windows shows an
# older file again in place of the one it deletes.
New-Item -ItemType Directory -Force $data | Out-Null
[IO.File]::WriteAllText("$data\clipboard.json", "[]")
Start-Lamhix $Exe $log
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Last-Results { $m = Select-String -Path $log -Pattern "results for .*" -Encoding UTF8 | Select-Object -Last 1; $m.Matches[0].Value }

# A picture with something to recognise, a text of several lines, and two files.
$picture = New-Object System.Drawing.Bitmap 1600, 900
$g = [System.Drawing.Graphics]::FromImage($picture)
$g.Clear([System.Drawing.Color]::SteelBlue)
$g.FillEllipse([System.Drawing.Brushes]::Gold, 500, 150, 600, 600)
$g.DrawString("Lamhix", (New-Object System.Drawing.Font "Segoe UI", 90), [System.Drawing.Brushes]::White, 40, 40)
$g.Dispose()
$Clip::SetText("fn main() {`r`n    println!(`"copied`");`r`n}"); Start-Sleep -Milliseconds 900
$files = New-Object System.Collections.Specialized.StringCollection
[void]$files.Add("$Root\README.md"); [void]$files.Add("$Root\docs")
$Clip::SetFileDropList($files); Start-Sleep -Milliseconds 900
$Clip::SetImage($picture); Start-Sleep 2

Send-Lamhix $Exe "clip " ""; Use-LamhixMouse 26 31; Send-LamhixKeys "6*8"
Result "the arrow back" ((Last-Results) -match '"6\*8": 48') (Last-Results)
Send-Lamhix $Exe "clip " ""
Result "all three kept" ((Last-Results) -match "Image 1600 . 900 \| 2 files: README.md, docs \| fn main") (Last-Results)
$stored = @(Get-ChildItem "$data\clipboard" -Filter *.png)
Result "image on disk" ($stored.Count -eq 3) "$($stored.Count) files, $([int](($stored | Measure-Object Length -Sum).Sum / 1KB)) KB"
Start-Sleep -Milliseconds 300
Save-LamhixWindow "$Out\clipboard-image.png"
Send-LamhixKeys "{DOWN}"; Save-LamhixWindow "$Out\clipboard-files.png"
Send-LamhixKeys "{DOWN}"; Save-LamhixWindow "$Out\clipboard-text.png"

# Actions from the end: Delete from history, Pin to top.
Send-LamhixKeys "^k{UP}{UP}{ENTER}"
Send-Lamhix $Exe "clip " ""
Result "pin to top" ((Last-Results) -match '"clip ": fn main') (Last-Results)
Save-LamhixWindow "$Out\clipboard-pinned.png"

# A password copied in a browser: it says so with a zero.
$secret = New-Object System.Windows.Forms.DataObject
$secret.SetText("hunter2 from a browser")
$secret.SetData("CanIncludeInClipboardHistory", (New-Object IO.MemoryStream (,[byte[]](0, 0, 0, 0))))
$Clip::SetDataObject($secret, $true, 20, 50); Start-Sleep -Milliseconds 900
Send-Lamhix $Exe "clip " ""
$kept = [IO.File]::ReadAllText("$data\clipboard.json")
Result "password not kept" ($kept -notmatch "hunter2" -and $kept -match "fn main") (Last-Results)

# The second action is "Copy without pasting".
$Clip::SetText("something else"); Start-Sleep -Milliseconds 900
Send-Lamhix $Exe "clip image" "^k{DOWN}{ENTER}"; Start-Sleep 1
$back = $Clip::GetImage()
$same = $back -and $back.Width -eq 1600 -and $back.Height -eq 900 -and
    $back.GetPixel(800, 450).ToArgb() -eq [System.Drawing.Color]::Gold.ToArgb() -and
    $back.GetPixel(5, 895).ToArgb() -eq [System.Drawing.Color]::SteelBlue.ToArgb()
Result "image back" ([bool]$same) "$($back.Width) x $($back.Height), formats: $($Clip::GetDataObject().GetFormats() -join ', ')"
Send-Lamhix $Exe "clip readme" "^k{DOWN}{ENTER}"; Start-Sleep 1
$list = $Clip::GetFileDropList()
Result "files back" ($list.Count -eq 2 -and $list[0] -eq "$Root\README.md") "$list"

Send-Lamhix $Exe "clip " ""
Result "no doubles" (([regex]::Matches((Last-Results), "Image 1600")).Count -eq 1) (Last-Results)
Send-Lamhix $Exe "clip image" "^k{UP}{ENTER}"; Start-Sleep 1
$stored = @(Get-ChildItem "$data\clipboard" -Filter *.png)
Result "kept to undo it" ($stored.Count -eq 3) "$($stored.Count) image files"
# The last action of a change clears the list, and the files go with it.
Send-Lamhix $Exe "undo " "^k{UP}{ENTER}"; Start-Sleep 1
$stored = @(Get-ChildItem "$data\clipboard" -Filter *.png)
Result "delete" ($stored.Count -eq 0) "$($stored.Count) image files left"

# Clearing (it asks for a second Enter) works with the history turned off too, and leaves
# the pinned one.
$settings = "clipboard_history = false`n" + [IO.File]::ReadAllText($script:TestSettings)
[IO.File]::WriteAllText($script:TestSettings, $settings); Start-Sleep 1
$before = [IO.File]::ReadAllText("$data\clipboard.json")
Send-Lamhix $Exe "clear clipboard history" "{ENTER}{ENTER}"; Start-Sleep 1
$after = [IO.File]::ReadAllText("$data\clipboard.json")
Result "clear while off" ($before -match "something else" -and $after -notmatch "something else|README" -and $after -match "fn main") "$($before.Length), then $($after.Length) characters"
& $Exe hide

# A mistake in the file while Lamhix runs: what it turned off stays off.
[IO.File]::WriteAllText($script:TestSettings, "clipboard_history = false`ntheme = dark`n"); Start-Sleep 1
Send-Lamhix $Exe "clip " ""; & $Exe hide; Start-Sleep 1
$Clip::SetText("copied after the mistake"); Start-Sleep -Milliseconds 900
$kept = [IO.File]::ReadAllText("$data\clipboard.json")
$told = Select-String -Path $log -Pattern "settings.toml: " -Quiet
Result "mistake in settings" ($told -and $kept -notmatch "after the mistake") "said so: $told"

if ($copiedBefore) { $Clip::SetText($copiedBefore) }
Get-TestLamhix | Stop-Process -Force
if ($script:fails) { exit 1 }
