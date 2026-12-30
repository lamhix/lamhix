$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
if (-not ("LamhixTestWin" -as [type])) {
    Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class LamhixTestWin {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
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
$english = [LamhixTestWin]::LoadKeyboardLayout("00000409", 0x80)
[LamhixTestWin]::ActivateKeyboardLayout($english, 0) | Out-Null

$Root = (Resolve-Path "$PSScriptRoot\..\..\..").Path
$env:LAMHIX_INSTANCE = "test"
function Get-TestLamhix { Get-Process lamhix -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $script:TestExe } }
function Start-Lamhix([string]$Exe, [string]$Log, [string]$More = "") {
    $script:TestExe = (Resolve-Path $Exe).Path
    Get-TestLamhix | Stop-Process -Force
    Start-Sleep 1
    $script:TestSettings = "$Root\target\test-settings.toml"
    Copy-Item "$Root\scripts\test\settings.toml" $script:TestSettings -Force
    $scripts = "$Root\target\scripts"
    Remove-Item -Recurse -Force $scripts -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $scripts | Out-Null
    Copy-Item "$Root\scripts\test\scripts\*.ps1" $scripts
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
        Write-Warning "Lamhix ended at once; starting it again"
    }
    Start-Sleep 4
}
function Save-LamhixWindow([string]$Out) {
    $h = (Get-TestLamhix | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle
    $r = New-Object LamhixTestWin+R
    [LamhixTestWin]::GetWindowRect($h, [ref]$r) | Out-Null
    $bmp = New-Object System.Drawing.Bitmap(($r.Rt - $r.L)), (($r.B - $r.T))
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
    $bmp.Save($Out)
}
function Test-LamhixInFront {
    $front = 0
    [LamhixTestWin]::GetWindowThreadProcessId([LamhixTestWin]::GetForegroundWindow(), [ref]$front) | Out-Null
    [bool](Get-TestLamhix | Where-Object { $_.Id -eq $front })
}
function Send-LamhixKeys([string]$Keys) {
    if (Test-LamhixInFront) { [System.Windows.Forms.SendKeys]::SendWait($Keys); Start-Sleep -Milliseconds 300 }
    else { Write-Warning "Lamhix is not in front; not pressing $Keys" }
}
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
function Send-Lamhix([string]$Exe, [string]$Query, [string]$Keys) {
    & $Exe hide
    [System.Windows.Forms.SendKeys]::SendWait("^%+{F11}")
    Start-Sleep -Milliseconds 400
    & $Exe search $Query
    Start-Sleep -Milliseconds 700
    if (-not $Keys) { return }
    Send-LamhixKeys $Keys; Start-Sleep -Milliseconds 200
}
