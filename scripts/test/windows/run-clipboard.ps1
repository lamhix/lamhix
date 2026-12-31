param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "clipboard"
$copiedBefore = $Clip::GetText()

$picture = New-Object System.Drawing.Bitmap 1600, 900
$g = [System.Drawing.Graphics]::FromImage($picture)
$g.Clear([System.Drawing.Color]::SteelBlue)
$g.FillEllipse([System.Drawing.Brushes]::Gold, 500, 150, 600, 600)
$g.DrawString("Lamhix", (New-Object System.Drawing.Font "Segoe UI", 90), [System.Drawing.Brushes]::White, 40, 40)
$g.Dispose()
Open-Lamhix "6*7" "{ENTER}"; Start-Sleep -Milliseconds 600
Result "copy an answer" ($Clip::GetText() -eq "42") "6*7 put 42 on the clipboard"
$Clip::SetText("fn main() {`r`n    println!(`"copied`");`r`n}"); Start-Sleep -Milliseconds 900
$files = New-Object System.Collections.Specialized.StringCollection
[void]$files.Add("$Root\README.md"); [void]$files.Add("$Root\docs")
$Clip::SetFileDropList($files); Start-Sleep -Milliseconds 900
$Clip::SetImage($picture); Start-Sleep 2

Open-Lamhix "clip " ""; Test-ArrowBack
Open-Lamhix "clip " ""
Result "all three kept" ((Get-Rows "clip ") -match "Image 1600 . 900 \| 2 files: README.md, docs \| fn main") (Get-Rows "clip ")
$stored = @(Get-ChildItem "$data\clipboard" -Filter *.png)
Result "image on disk" ($stored.Count -eq 3) "$($stored.Count) files, $([int](($stored | Measure-Object Length -Sum).Sum / 1KB)) KB"
Start-Sleep -Milliseconds 300
Save-LamhixWindow "$Out\clipboard-image.png"
Send-LamhixKeys "{DOWN}"; Save-LamhixWindow "$Out\clipboard-files.png"
Send-LamhixKeys "{DOWN}"; Save-LamhixWindow "$Out\clipboard-text.png"

Send-LamhixKeys "^k{UP}{UP}{ENTER}"
Open-Lamhix "clip " ""
Result "pin to top" ((Get-Rows "clip ") -match "^fn main") (Get-Rows "clip ")
Save-LamhixWindow "$Out\clipboard-pinned.png"

$secret = New-Object System.Windows.Forms.DataObject
$secret.SetText("hunter2 from a browser")
$secret.SetData("CanIncludeInClipboardHistory", (New-Object IO.MemoryStream (,[byte[]](0, 0, 0, 0))))
$Clip::SetDataObject($secret, $true, 20, 50); Start-Sleep -Milliseconds 900
Open-Lamhix "clip " ""
$kept = [IO.File]::ReadAllText("$data\clipboard.json")
Result "password not kept" ($kept -notmatch "hunter2" -and $kept -match "fn main") (Get-Rows "clip ")

$Clip::SetText("something else"); Start-Sleep -Milliseconds 900
Open-Lamhix "clip image" "^k{DOWN}{ENTER}"; Start-Sleep 1
$back = $Clip::GetImage()
$same = $back -and $back.Width -eq 1600 -and $back.Height -eq 900 -and
    $back.GetPixel(800, 450).ToArgb() -eq [System.Drawing.Color]::Gold.ToArgb() -and
    $back.GetPixel(5, 895).ToArgb() -eq [System.Drawing.Color]::SteelBlue.ToArgb()
Result "image back" ([bool]$same) "$($back.Width) x $($back.Height), formats: $($Clip::GetDataObject().GetFormats() -join ', ')"
Open-Lamhix "clip readme" "^k{DOWN}{ENTER}"; Start-Sleep 1
$list = $Clip::GetFileDropList()
Result "files back" ($list.Count -eq 2 -and $list[0] -eq "$Root\README.md") "$list"

Open-Lamhix "clip " ""
Result "no doubles" (([regex]::Matches((Get-Rows "clip "), "Image 1600")).Count -eq 1) (Get-Rows "clip ")
Open-Lamhix "clip image" "^k{UP}{ENTER}"; Start-Sleep 1
$stored = @(Get-ChildItem "$data\clipboard" -Filter *.png)
Result "kept to undo it" ($stored.Count -eq 3) "$($stored.Count) image files"
Open-Lamhix "undo " "^k{UP}{ENTER}"; Start-Sleep 1
$stored = @(Get-ChildItem "$data\clipboard" -Filter *.png)
Result "delete" ($stored.Count -eq 0) "$($stored.Count) image files left"

Set-Setting "clipboard_history = false"; Start-Sleep 1
$before = [IO.File]::ReadAllText("$data\clipboard.json")
Open-Lamhix "clear clipboard history" "{ENTER}{ENTER}"; Start-Sleep 1
$after = [IO.File]::ReadAllText("$data\clipboard.json")
Result "clear while off" ($before -match "something else" -and $after -notmatch "something else|README" -and $after -match "fn main") "$($before.Length), then $($after.Length) characters"
Hide-Lamhix

Save-Settings "clipboard_history = false`ntheme = dark`n"; Start-Sleep 1
Open-Lamhix "clip " ""; Hide-Lamhix; Start-Sleep 1
$Clip::SetText("copied after the mistake"); Start-Sleep -Milliseconds 900
$kept = [IO.File]::ReadAllText("$data\clipboard.json")
$told = Test-Log "settings.toml: "
Result "mistake in settings" ($told -and $kept -notmatch "after the mistake") "said so: $told"

if ($copiedBefore) { $Clip::SetText($copiedBefore) }
Stop-Part
