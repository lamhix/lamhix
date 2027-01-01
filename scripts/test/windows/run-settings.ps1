param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "settings"
Open-Lamhix "" "^,"; Start-Sleep -Milliseconds 500; Save-LamhixWindow "$Out\settings-1.png"
foreach ($page in 2..10) { Send-LamhixKeys "{TAB}"; Save-LamhixWindow "$Out\settings-$page.png" }
Look "every page" "settings-1.png to settings-10.png"

Open-Lamhix "" "^,"; Send-LamhixKeys "night mode"; Start-Sleep -Milliseconds 500
Save-LamhixWindow "$Out\settings-find.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
$found = Test-Log 'found "Theme" in Appearance'
if ($found) { Send-LamhixKeys "{ENTER}{DOWN}{ENTER}"; Start-Sleep -Milliseconds 500 }
Result "find a setting" ($found -and (Test-Settings 'theme = "dark"')) "`"night mode`" goes to the theme, and Enter changes it"

function Get-Spot { if ((Get-Last "window at ") -match "window at (\S+) (\S+)") { [double]$Matches[1]; [double]$Matches[2] } }
Open-Lamhix "" ""; $usual = Get-Spot
$all = New-Object LamhixTestWin+R; $inside = New-Object LamhixTestWin+R; $front = [LamhixTestWin]::GetForegroundWindow()
[LamhixTestWin]::GetWindowRect($front, [ref]$all) | Out-Null; [LamhixTestWin]::GetClientRect($front, [ref]$inside) | Out-Null
$outside = "$($all.Rt - $all.L)x$($all.B - $all.T)"
Result "no frame around it" ($outside -eq "$($inside.Rt)x$($inside.B)") "$outside outside, $($inside.Rt)x$($inside.B) inside"
Open-Setting "place on the screen"
Send-LamhixKeys "{ENTER}{UP 21}{LEFT 21}"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\settings-place.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
$saved = (Test-Settings "open_at = 100") -and (Test-Settings "open_across = 0")
Open-Lamhix "" ""; $corner = Get-Spot
$area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
Result "place, in a corner" ($saved -and $corner[1] -lt $usual[1] -and $corner[1] -le $area.Y + 8) "from $usual to $corner"
Open-Setting "place on the screen"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400
Use-LamhixMouse 200 40 280 90; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
Open-Lamhix "" ""; Save-LamhixWindow "$Out\settings-dragged.png"; $dragged = Get-Spot
Result "place, with the mouse" ([math]::Abs($dragged[0] - $corner[0] - 80) -le 3 -and [math]::Abs($dragged[1] - $corner[1] - 50) -le 3) "from $corner to $dragged"
Open-Setting "place on the screen"; Send-LamhixKeys "{BACKSPACE}"; Start-Sleep -Milliseconds 500
$saved = (Get-Settings) -match "(?m)^open_a"
Open-Lamhix "" ""; $back = Get-Spot
Result "place, the usual" (-not $saved -and "$back" -eq "$usual") "back to $back"
Open-Setting "place on the screen"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\settings-lines.png"
Use-LamhixMouse 200 100 222 60; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
Open-Lamhix "" ""; $held = Get-Spot
Result "the centre line holds" ($held[0] -eq $usual[0] -and $held[1] -ne $usual[1]) "from $usual to $held"
Open-Setting "place on the screen"; Send-LamhixKeys "{BACKSPACE}"; Start-Sleep -Milliseconds 500
Open-Setting "place on the screen"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400
Use-LamhixMouse 717 200 757 200; Save-LamhixWindow "$Out\settings-larger.png"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
Open-Lamhix "" ""; Save-LamhixWindow "$Out\larger.png"; $larger = Get-Spot
$wide = if ((Get-Last "window at ") -match "window at \S+ \S+ (\S+)") { [double]$Matches[1] }
Result "larger by an edge" ($wide -eq 800 -and $larger[0] -eq $usual[0] - 40 -and $larger[1] -eq $usual[1]) "$wide wide, from $usual to $larger"
Open-Setting "place on the screen"; Send-LamhixKeys "{BACKSPACE}"; Start-Sleep -Milliseconds 500
Stop-Part
