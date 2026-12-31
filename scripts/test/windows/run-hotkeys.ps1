param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "hotkeys"
$copiedBefore = $Clip::GetText()
Start-Form
Open-Lamhix "sig" "^k{UP}{UP}{ENTER}"
Save-LamhixWindow "$Out\hotkeys-record.png"
Send-LamhixKeys "^%+{F10}"
Result "set a hotkey" (Test-Settings '"snippet:sig" = "Ctrl+Alt+Shift+F10"') "from Ctrl+K on a snippet"
Save-LamhixWindow "$Out\hotkeys-row.png"
Hide-Lamhix; Focus-Form
Send-Keys "^%+{F10}"
Result "use it in an app" ((Get-FormText) -like "Best regards,*Sam") (Get-FormText)

Open-Lamhix "stamp" "^k{UP}{UP}{ENTER}"
Send-LamhixKeys "^%+{F10}"
Save-LamhixWindow "$Out\hotkeys-taken.png"
Send-LamhixKeys "{ESC}"
Result "taken by another" (-not (Test-Settings '"snippet:stamp" = "Ctrl+Alt+Shift+F10"')) "hotkeys-taken.png says who has it"

Open-Lamhix "stamp" "^k{UP}{UP}{ENTER}"
Send-LamhixKeys "^%+{F5}"
Result "saved with one step" (Test-Settings '"snippet:stamp" = "Ctrl+Alt+Shift+F5"') "before a second is added"
Send-LamhixKeys "^k{UP}{UP}{UP}{ENTER}"
Save-LamhixWindow "$Out\hotkeys-first-step.png"
Send-LamhixKeys "w"
Save-LamhixWindow "$Out\hotkeys-two-steps.png"
Result "set two steps" (Test-Settings '"snippet:stamp" = "Ctrl+Alt+Shift+F5 then W"') "hotkeys-first-step.png waits for the second"
Hide-Lamhix; Focus-Form
Send-Keys "^{HOME}^+{END}{DEL}"; Send-Keys "w"; Send-Keys "^%+{F5}"; Send-Keys "w"
$text = Get-FormText
Result "use two steps" ($text -like "wChecked on *") $text
Send-Keys "^{HOME}^+{END}{DEL}"; Send-Keys "^%+{F5}"; Start-Sleep 2; Send-Keys "w"
Result "only for a moment" ((Get-FormText) -eq "w") "w typed later is a w: $(Get-FormText)"

Open-Lamhix "f downloads" ""
Click-Lamhix 300 95 -Right
Save-LamhixWindow "$Out\hotkeys-menu.png"
Click-Lamhix 340 283
Save-LamhixWindow "$Out\hotkeys-menu-clicked.png"
Result "click in the menu" (Test-LamhixInFront) "hotkeys-menu-clicked.png asks for the keys"
Send-LamhixKeys "{ESC}"; Hide-Lamhix

Open-Lamhix "stamp" "^k{UP}{ENTER}"
Send-LamhixKeys "qq"
Save-LamhixWindow "$Out\hotkeys-name.png"
Send-LamhixKeys "{ENTER}"
Open-Lamhix "qq" ""
Result "short name" ((Test-Settings '"snippet:stamp" = "qq"') -and (Get-Rows "qq").StartsWith("stamp")) (Get-Rows "qq")
Hide-Lamhix
Open-Lamhix "clipboard history" "^k{UP}{ENTER}"
Send-LamhixKeys "hh"; Send-LamhixKeys "{ENTER}"
Open-Lamhix "" "hh zz"
Save-LamhixWindow "$Out\hotkeys-name-space.png"
Result "and a space" (Test-Log 'results for "clip zz"') "hh zz is clip zz"
Hide-Lamhix

Open-Setting "clipboard hotkey"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 300
Send-LamhixKeys "^%+{F9}"; Send-LamhixKeys "{ENTER}"
Save-LamhixWindow "$Out\hotkeys-settings.png"
Result "set in the settings" (Test-Settings '"mode:clipboard" = "Ctrl+Alt+Shift+F9"') "hotkeys-settings.png"
Send-LamhixKeys "{ESC}"; Hide-Lamhix; Focus-Form
Send-Keys "^%+{F9}"
$open = Test-LamhixInFront
Save-LamhixWindow "$Out\hotkeys-clipboard.png"
if ($open) { Send-Keys "^%+{F9}" }
Result "open, then close" ($open -and -not (Test-LamhixInFront)) "clipboard history from its own hotkey"

$text = (Get-Settings) -replace '(?m)^\[hotkeys\]\r?\n', "[hotkeys]`n`"cmd:clearclipboard`" = `"Ctrl+Alt+Shift+F8`"`n`"layout:left`" = `"Ctrl+Alt+Shift+F7`"`n"
Save-Settings $text
Open-Lamhix "" ""; Hide-Lamhix; Focus-Form
Send-Keys "^%+{F8}"
Save-LamhixWindow "$Out\hotkeys-asks.png"
Result "asks first" (-not (Test-Log "run ClearClipboard")) "hotkeys-asks.png waits for a second Enter"
Hide-Lamhix; Focus-Form
Send-Keys "^%+{F7}"
$b = (Read-Form | Select-Object -First 1) -split ","
$wa = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
Result "window layout" ([math]::Abs(([int]$b[0] + [int]$b[2]) - ($wa.X + $wa.Width / 2)) -le 10) "rect $($b -join ',')"

$text = (Get-Settings)
if ($text -notmatch '(?m)^\[hotkeys\]') { $text += "`n[hotkeys]`n" }
$text = $text -replace '(?m)^\[hotkeys\]\r?\n', "[hotkeys]`n`"cmd:fixlayout`" = `"Ctrl+Alt+Shift+F6`"`n"
Save-Settings $text
Open-Lamhix "" ""; Hide-Lamhix
function From-Codes([int[]]$Codes) { [string]::new([char[]]$Codes) }
$salam = From-Codes 0x627, 0x644, 0x633, 0x644, 0x627, 0x645
$chrome = From-Codes 0x624, 0x627, 0x642, 0x62E, 0x629, 0x62B
function Fix-Text([string]$Typed) {
    Focus-Form
    $Clip::SetText($Typed)
    Send-Keys "^{HOME}^+{END}^v"
    $files = New-Object System.Collections.Specialized.StringCollection
    [void]$files.Add($script:TestSettings)
    $Clip::SetFileDropList($files)
    Send-Keys "^{HOME}^+{END}"
    Send-Keys "^%+{F6}"
    Start-Sleep -Milliseconds 600
    Get-FormText
}
$fixed = Fix-Text "hgsghl"
Result "fix to Arabic" ($fixed -eq $salam) "hgsghl became $fixed"
$fixed = Fix-Text $chrome
Result "fix to English" ($fixed -eq "chrome") "became $fixed"
$fixed = Fix-Text (From-Codes 0x10D2, 0x10D0, 0x10DB, 0x10D0, 0x10E0, 0x10EF, 0x10DD, 0x10D1, 0x10D0)
Result "fix from Georgian" ($fixed -eq "gamarjoba") "became $fixed"
$fixed = Fix-Text (From-Codes 0xCD08, 0xAC1C, 0x3161, 0x3137)
Result "fix from Korean" ($fixed -eq "chrome") "became $fixed"
$files = $Clip::GetFileDropList()
Result "clipboard kept" ($files.Count -eq 1 -and $files[0] -eq $script:TestSettings) "the copied file is still there: $files"
$clips = Get-Content "$data\clipboard.json" -Raw -Encoding UTF8
Result "not in the history" (-not $clips.Contains($salam)) "fixed text is not recorded as copied"
Send-Keys "^{END}"; Send-Keys "^%+{F6}"; Start-Sleep 1
Result "nothing selected" ((Get-FormText) -eq "chrome") "still $(Get-FormText); a notification says to select text first"
if ($copiedBefore) { $Clip::SetText($copiedBefore) }

Stop-Form
Stop-Part
