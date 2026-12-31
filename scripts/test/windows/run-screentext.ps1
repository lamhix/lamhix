param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
$ready = "$Out\textform.txt"
Remove-Item $ready -ErrorAction SilentlyContinue
Start-Part "screentext"
$copiedBefore = $Clip::GetText()
$form = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\textform.ps1`" -Ready `"$ready`""
for ($i = 0; $i -lt 20 -and -not (Test-Path $ready); $i++) { Start-Sleep -Milliseconds 500 }
Start-Sleep -Milliseconds 500
$pointer = [System.Windows.Forms.Cursor]::Position
Set-Pointer 210 155
$Clip::SetText("before")

Open-Lamhix "screen text" "{ENTER}"; Start-Sleep 1
Save-Screen "$Out\screentext-cover.png"
$covered = Test-LamhixInFront
Result "cover" $covered "screentext-cover.png"
if ($covered) {
    [LamhixTestWin]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    Set-Pointer 500 250; Set-Pointer 895 385
    Save-Screen "$Out\screentext-drag.png"
    [LamhixTestWin]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep 2
    $got = $Clip::GetText() -replace "`r", ""
    $want = "Error: connection refused (port 3000)`n" + [IO.File]::ReadAllText($ready)
    [void][Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType = WindowsRuntime]
    if (-not ([Windows.Media.Ocr.OcrEngine]::AvailableRecognizerLanguages | Where-Object LanguageTag -like "ar*")) {
        Skip "Arabic text" "Windows has no text recognition for it here"
        $got = ($got -split "`n")[0]; $want = ($want -split "`n")[0]
    }
    Result "text copied" ($got -ceq $want) ($got -replace "`n", " / ")
    if ($got -cne $want) { "     wanted                 " + ($want -replace "`n", " / ") }
    Result "cover gone" (-not (Test-LamhixInFront)) ""

    $Clip::SetText("before")
    Open-Lamhix "screen text" "{ENTER}"; Start-Sleep 1
    Send-LamhixKeys "{ESC}"; Start-Sleep -Milliseconds 500
    Result "Esc cancels" (-not (Test-LamhixInFront) -and $Clip::GetText() -eq "before") ""
}
[System.Windows.Forms.Cursor]::Position = $pointer
Stop-Process -Id $form.Id -ErrorAction SilentlyContinue
if ($copiedBefore) { $Clip::SetText($copiedBefore) }
Stop-Part
