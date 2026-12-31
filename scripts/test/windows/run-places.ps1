param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class LamhixPlace {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int what, out R r, int size);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  public static R Frame(IntPtr h) { R r; DwmGetWindowAttribute(h, 9, out r, 16); return r; }
}
'@
Start-Part "places"
Save-Settings "mouse_keys = `"Ctrl+Alt`"`n$(Get-Settings)`n[hotkeys]`n`"layout:left`" = `"Ctrl+Alt+Shift+F7`"`n[places]`n`"Far Corner`" = `"90 90 10 10`"`n"
Open-Lamhix "" ""; Hide-Lamhix

Start-Form 240
$handle = $script:formWindow
$work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
function Get-Place {
    $r = [LamhixPlace]::Frame($handle)
    $part = { param($at, $size) [math]::Round($at * 100 / $size) }
    @((& $part ($r.L - $work.X) $work.Width), (& $part ($r.T - $work.Y) $work.Height), (& $part ($r.Rt - $r.L) $work.Width), (& $part ($r.B - $r.T) $work.Height))
}
function Test-Place([string]$Name, [int[]]$Want) {
    for ($i = 0; $i -lt 20; $i++) {
        $is = Get-Place
        $off = 0..3 | Where-Object { [math]::Abs($is[$_] - $Want[$_]) -gt 1 }
        if (-not $off) { break }
        Start-Sleep -Milliseconds 100
    }
    Result $Name (-not $off) "is $($is -join ' '), wanted $($Want -join ' ') percent"
}
function By-Name([string]$Name) { Focus-Form; Open-Lamhix $Name "{ENTER}" }
$first = Get-Place
$before = [System.Windows.Forms.Cursor]::Position
$ctrl, $alt, $escape = 0x11, 0x12, 0x1B
function Key([byte]$Key, [switch]$Up) { [LamhixPlace]::keybd_event($Key, 0, $(if ($Up) { 2 } else { 0 }), [UIntPtr]::Zero); Start-Sleep -Milliseconds 40 }
$held = @($ctrl, $alt)
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$scale = [System.Drawing.Graphics]::FromHwnd([IntPtr]::Zero).DpiX / 96
function With-Mouse([int[][]]$Moves, [string]$Shot, [switch]$Stop) {
    $r = [LamhixPlace]::Frame($handle)
    $x, $y = (($r.L + $r.Rt) / 2), (($r.T + $r.B) / 2)
    Set-Pointer $x $y
    foreach ($key in $held) { Key $key }
    Start-Sleep -Milliseconds 80
    foreach ($move in $Moves) {
        $toX, $toY = ($screen.X + $screen.Width * $move[0] / 100), ($screen.Y + $screen.Height * $move[1] / 100)
        foreach ($i in 1..8) { Set-Pointer ($x + ($toX - $x) * $i / 8) ($y + ($toY - $y) * $i / 8) }
        $x, $y = $toX, $toY
        Start-Sleep -Milliseconds 60
    }
    if ($Shot) { Start-Sleep -Milliseconds 350; Save-Screen $Shot }
    if ($Stop) { Key $escape; Key $escape -Up }
    foreach ($key in $held) { Key $key -Up }
    Start-Sleep -Milliseconds 300
}

try {
By-Name "left half"; Test-Place "left half" 0, 0, 50, 100
By-Name "center third"; Test-Place "center third" 33, 0, 33, 100
By-Name "far corner"; Start-Sleep -Milliseconds 500
$r = [LamhixPlace]::Frame($handle)
Result "larger than its place" ([math]::Abs($r.Rt - $work.Right) -le 2 -and [math]::Abs($r.B - $work.Bottom) -le 2 -and ($r.Rt - $r.L) -gt $work.Width * 0.11) "it ends at $($r.Rt) $($r.B), the screen at $($work.Right) $($work.Bottom)"
By-Name "right two thirds"; Test-Place "two thirds" 33, 0, 67, 100
By-Name "bottom left"; Test-Place "a corner" 0, 50, 50, 50
By-Name "maximize window"; Start-Sleep -Milliseconds 300
Result "maximized" ([LamhixPlace]::IsZoomed($handle)) ""
By-Name "right half"; Test-Place "from maximized" 50, 0, 50, 100
By-Name "restore window"; Test-Place "back to its first place" $first
By-Name "minimize window"; Start-Sleep -Milliseconds 400
Result "minimized" ([LamhixPlace]::IsIconic($handle)) ""
[LamhixPlace]::ShowWindow($handle, 9) | Out-Null; Start-Sleep -Milliseconds 300

Focus-Form
foreach ($size in 50, 67, 33, 50) {
    [System.Windows.Forms.SendKeys]::SendWait("^%+{F7}")
    Test-Place "its hotkey, $size percent" 0, 0, $size, 100
}
By-Name "restore window"; Test-Place "back after four" $first
By-Name "left half"; By-Name "right third"; By-Name "undo last"; Test-Place "undo the last move" @(0, 0, 50, 100)
By-Name "undo last"; Test-Place "undo one more" $first

Focus-Form
With-Mouse @(, @(10, 50)) "$Out\places-shadow.png"; Test-Place "mouse to the left" 0, 0, 50, 100
With-Mouse @(@(90, 50), @(50, 50), @(12, 50), @(50, 50), @(90, 50)); Test-Place "there and back" 50, 0, 50, 100
With-Mouse @(, @(68, 50)); Test-Place "nearer the middle" 33, 0, 67, 100
With-Mouse @(, @(90, 90)) "$Out\places-shadow-corner.png"; Test-Place "to a corner" 50, 50, 50, 50
With-Mouse @(, @(50, 50)); Start-Sleep -Milliseconds 400; $middle = Get-Place
With-Mouse @(, @(10, 50)); With-Mouse @(, @(50, 50)); Test-Place "the middle" $middle
Result "in the middle" ([math]::Abs($middle[0] * 2 + $middle[2] - 100) -le 2 -and $middle[2] -lt 90) "$middle"
With-Mouse @(, @(50, 92)); Test-Place "the bottom puts it back" $first
With-Mouse @(, @(50, 8)); Start-Sleep -Milliseconds 300
Result "the top maximizes" ([LamhixPlace]::IsZoomed($handle)) ""
With-Mouse @(, @(50, 92)); Test-Place "the bottom again" $first
With-Mouse @(, @(10, 50)) -Stop; Test-Place "Esc leaves it" $first
With-Mouse @(); Test-Place "without moving" $first

Set-Setting 'mouse_keys = "Shift"'
Open-Lamhix "" ""; Hide-Lamhix; Focus-Form
$held = @(0x10)
With-Mouse @(, @(90, 50)); Test-Place "with one key" 50, 0, 50, 100
With-Mouse @(, @(10, 50)) -Stop; Test-Place "another key meanwhile" 50, 0, 50, 100

By-Name "place window on grid"
Save-LamhixWindow "$Out\places-grid.png"
Send-LamhixKeys "{RIGHT}{RIGHT}{RIGHT}{RIGHT}{RIGHT}{RIGHT}+{LEFT}"
Send-LamhixKeys "{ENTER}"; Test-Place "on the squares" 50, 0, 42, 100

By-Name "save this window"; Start-Sleep -Milliseconds 500
Send-LamhixKeys "Reading"
Save-LamhixWindow "$Out\places-save.png"
Send-LamhixKeys "{ENTER}"
Result "a place is kept" ((Get-Settings) -match 'Reading = "50 0 42 100"') ""
Save-LamhixWindow "$Out\places-settings-own.png"
By-Name "left half"; Start-Sleep -Milliseconds 300
By-Name "reading"; Test-Place "a place of your own" 50, 0, 42, 100

Hide-Lamhix; Focus-Form
Open-Setting "gap around windows"; Start-Sleep -Milliseconds 300
Save-LamhixWindow "$Out\places-settings.png"
Send-LamhixKeys "{ENTER}{DOWN}{DOWN}{ENTER}"
Result "gap" ((Get-Settings) -match '(?m)^window_gap = 16\r?$') ""
Send-LamhixKeys "ready hotkeys{ENTER}"; Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 400
Result "ready hotkeys" ((Get-Settings) -match '"layout:right" = "Ctrl\+Alt\+ArrowRight"' -and (Get-Settings) -match '"layout:left" = "Ctrl\+Alt\+Shift\+F7"') "the one that was there stays"
Send-LamhixKeys "{DOWN}{DOWN}{DOWN}{DOWN}{DOWN}{DOWN}{DOWN}{DOWN}"
Save-LamhixWindow "$Out\places-settings-list.png"
Hide-Lamhix; Focus-Form
[System.Windows.Forms.SendKeys]::SendWait("^%{RIGHT}"); Start-Sleep -Milliseconds 700
$r = [LamhixPlace]::Frame($handle); $gap = [math]::Round(16 * $scale)
Result "with the gap" ([math]::Abs($work.Right - $r.Rt - $gap) -le 2 -and [math]::Abs($r.T - $work.Y - $gap) -le 2 -and [math]::Abs($r.L - $work.X - $work.Width / 2 - $gap / 2) -le 2) "$($r.L) $($r.T) $($r.Rt) $($r.B)"
Focus-Form
[System.Windows.Forms.SendKeys]::SendWait("^%w"); Start-Sleep -Milliseconds 250; [System.Windows.Forms.SendKeys]::SendWait("s"); Start-Sleep -Milliseconds 700
$r = [LamhixPlace]::Frame($handle)
Result "in two steps" ([math]::Abs(($r.L + $r.Rt) / 2 - $work.X - $work.Width / 2) -le 3 -and [math]::Abs($r.Rt - $r.L - ($work.Width - 4 * $gap) / 3) -le 3) "Ctrl+Alt+W, then S"
}
finally {
    Key $alt -Up; Key $ctrl -Up; Key 0x10 -Up
    [System.Windows.Forms.Cursor]::Position = $before
    Stop-Form
}
Stop-Part
