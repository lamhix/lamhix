# Shared helpers: start Lamhix with the test settings and capture its window.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
if (-not ("LamhixTestWin" -as [type])) {
    Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class LamhixTestWin {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr LoadKeyboardLayout(string id, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr ActivateKeyboardLayout(IntPtr layout, uint flags);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
}
'@
}
[LamhixTestWin]::SetProcessDPIAware() | Out-Null
# SendKeys finds the keys on this program's keyboard. On one without a K, Ctrl+K would arrive
# as a typed k. (0x80: nobody else is told.) The keyboard you use stays as it is.
$english = [LamhixTestWin]::LoadKeyboardLayout("00000409", 0x80)
[LamhixTestWin]::ActivateKeyboardLayout($english, 0) | Out-Null

$Root = (Resolve-Path "$PSScriptRoot\..\..\..").Path
# The test copy runs beside the Lamhix you use: its own socket (LAMHIX_INSTANCE) and
# settings, and only it is stopped and captured.
$env:LAMHIX_INSTANCE = "test"
function Get-TestLamhix { Get-Process lamhix -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $script:TestExe } }
# $More: a folder with more extensions to start with.
function Start-Lamhix([string]$Exe, [string]$Log, [string]$More = "") {
    $script:TestExe = (Resolve-Path $Exe).Path
    Get-TestLamhix | Stop-Process -Force
    # Let the old one release its single-instance pipe, or the new one just hands over.
    Start-Sleep 1
    # A fresh copy each run: the settings screen check writes to it.
    $script:TestSettings = "$Root\target\test-settings.toml"
    Copy-Item "$Root\scripts\test\settings.toml" $script:TestSettings -Force
    # Script commands live beside the settings file.
    $scripts = "$Root\target\scripts"
    Remove-Item -Recurse -Force $scripts -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $scripts | Out-Null
    Copy-Item "$Root\scripts\test\scripts\*.ps1" $scripts
    # And extensions: the example one.
    $extensions = "$Root\target\extensions"
    Remove-Item -Recurse -Force $extensions -ErrorAction SilentlyContinue
    New-Item -ItemType Directory "$extensions\hello" | Out-Null
    Copy-Item "$Root\crates\lamhix-core\src\plugins\hello\*" "$extensions\hello"
    if ($More) { Copy-Item "$More\*" $extensions -Recurse }
    $env:LAMHIX_SETTINGS = $script:TestSettings
    $env:RUST_LOG = "lamhix=debug,lamhix_core=info"
    foreach ($try in 1..3) {
        $started = Start-Process -FilePath $Exe -ArgumentList "--hidden" -RedirectStandardError $Log -WindowStyle Hidden -PassThru
        Start-Sleep 2
        if (-not $started.HasExited) { break }
        # The one before it was still on its way out.
        Write-Warning "Lamhix ended at once; starting it again"
    }
    Start-Sleep 4   # apps, icons, rates, bookmarks and the file index load
}
function Save-LamhixWindow([string]$Out) {
    $h = (Get-TestLamhix | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle
    $r = New-Object LamhixTestWin+R
    [LamhixTestWin]::GetWindowRect($h, [ref]$r) | Out-Null
    $bmp = New-Object System.Drawing.Bitmap(($r.Rt - $r.L)), (($r.B - $r.T))
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
    $bmp.Save($Out)
}
# Whether the test copy's window is the one in front (keys would go to it).
function Test-LamhixInFront {
    $front = 0
    [LamhixTestWin]::GetWindowThreadProcessId([LamhixTestWin]::GetForegroundWindow(), [ref]$front) | Out-Null
    [bool](Get-TestLamhix | Where-Object { $_.Id -eq $front })
}
# Press keys in the test copy, only while it is in front.
function Send-LamhixKeys([string]$Keys) {
    if (Test-LamhixInFront) { [System.Windows.Forms.SendKeys]::SendWait($Keys); Start-Sleep -Milliseconds 300 }
    else { Write-Warning "Lamhix is not in front; not pressing $Keys" }
}
# Click a point of the test copy's window, only while it is in front, and put the pointer
# back where it was.
function Click-Lamhix([int]$X, [int]$Y, [switch]$Right) {
    if (-not (Test-LamhixInFront)) { Write-Warning "Lamhix is not in front; not clicking"; return }
    $r = New-Object LamhixTestWin+R
    [LamhixTestWin]::GetWindowRect([LamhixTestWin]::GetForegroundWindow(), [ref]$r) | Out-Null
    $before = [System.Windows.Forms.Cursor]::Position
    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point ($r.L + $X), ($r.T + $Y)
    Start-Sleep -Milliseconds 150
    $down, $up = if ($Right) { 8, 16 } else { 2, 4 }
    [LamhixTestWin]::mouse_event($down, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60
    [LamhixTestWin]::mouse_event($up, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 300
    [System.Windows.Forms.Cursor]::Position = $before
}
# Press the left button at a point of the test copy's window and let go at another, or press
# it $Times at the same one. Points are those of a display at 100%.
function Use-LamhixMouse([int]$X, [int]$Y, [int]$ToX = $X, [int]$ToY = $Y, [int]$Times = 1) {
    if (-not (Test-LamhixInFront)) { Write-Warning "Lamhix is not in front; not clicking"; return }
    $r = New-Object LamhixTestWin+R
    [LamhixTestWin]::GetWindowRect([LamhixTestWin]::GetForegroundWindow(), [ref]$r) | Out-Null
    $scale = [System.Drawing.Graphics]::FromHwnd([IntPtr]::Zero).DpiX / 96
    $before = [System.Windows.Forms.Cursor]::Position
    function Go([double]$Part) {
        [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point `
            ([int]($r.L + $scale * ($X + ($ToX - $X) * $Part))), ([int]($r.T + $scale * ($Y + ($ToY - $Y) * $Part)))
        Start-Sleep -Milliseconds 60
    }
    Go 0; Start-Sleep -Milliseconds 100
    foreach ($click in 1..$Times) {
        [LamhixTestWin]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
        if ($X -ne $ToX -or $Y -ne $ToY) { Go 0.3; Go 0.6; Go 1 }
        [LamhixTestWin]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
    }
    Start-Sleep -Milliseconds 300
    [System.Windows.Forms.Cursor]::Position = $before
}
# Show Lamhix with $Query typed, then press $Keys (SendKeys syntax) if given.
# Windows lets an app come to the front only on a real hotkey, so the test copy is opened
# with its own (Ctrl+Alt+Shift+F11, from the test settings) before the text is set.
function Send-Lamhix([string]$Exe, [string]$Query, [string]$Keys) {
    & $Exe hide
    [System.Windows.Forms.SendKeys]::SendWait("^%+{F11}")
    Start-Sleep -Milliseconds 400
    & $Exe search $Query
    Start-Sleep -Milliseconds 700
    if (-not $Keys) { return }
    Send-LamhixKeys $Keys; Start-Sleep -Milliseconds 200
}
