# "Copy Text From Screen": drags over a window with English, Arabic and mixed text and checks
# what is copied, then cancels with Esc. Needs Windows' Arabic and English text recognition.
# Takes about 30 seconds, moves the pointer, and puts the last text you copied back.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-screentext.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix-screentext.log"
$ready = "$Out\textform.txt"
Remove-Item $ready -ErrorAction SilentlyContinue
$Clip = [System.Windows.Forms.Clipboard]
$copiedBefore = $Clip::GetText()
Start-Lamhix $Exe $log
$form = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\textform.ps1`" -Ready `"$ready`""
for ($i = 0; $i -lt 20 -and -not (Test-Path $ready); $i++) { Start-Sleep -Milliseconds 500 }
Start-Sleep -Milliseconds 500
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Save-Screen([string]$Path) {
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $picture.Save($Path)
}
function Pointer([int]$X, [int]$Y) { [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point $X, $Y; Start-Sleep -Milliseconds 80 }
$pointer = [System.Windows.Forms.Cursor]::Position
Pointer 210 155
$Clip::SetText("before")

Send-Lamhix $Exe "screen text" "{ENTER}"; Start-Sleep 1
Save-Screen "$Out\screentext-cover.png"
$covered = Test-LamhixInFront
Result "cover" $covered "screentext-cover.png"
if ($covered) {
    [LamhixTestWin]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    Pointer 500 250; Pointer 895 385
    Save-Screen "$Out\screentext-drag.png"
    [LamhixTestWin]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep 2
    $got = $Clip::GetText() -replace "`r", ""
    $want = "Error: connection refused (port 3000)`n" + [IO.File]::ReadAllText($ready)
    Result "text copied" ($got -ceq $want) ($got -replace "`n", " / ")
    if ($got -cne $want) { "     wanted                 " + ($want -replace "`n", " / ") }
    Result "cover gone" (-not (Test-LamhixInFront)) ""

    $Clip::SetText("before")
    Send-Lamhix $Exe "screen text" "{ENTER}"; Start-Sleep 1
    Send-LamhixKeys "{ESC}"; Start-Sleep -Milliseconds 500
    Result "Esc cancels" (-not (Test-LamhixInFront) -and $Clip::GetText() -eq "before") ""
}
[System.Windows.Forms.Cursor]::Position = $pointer
Stop-Process -Id $form.Id -ErrorAction SilentlyContinue
if ($copiedBefore) { $Clip::SetText($copiedBefore) }
Get-TestLamhix | Stop-Process -Force
if ($script:fails) { exit 1 }
