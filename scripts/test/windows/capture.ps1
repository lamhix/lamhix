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
}
'@
}
[LamhixTestWin]::SetProcessDPIAware() | Out-Null

$Root = (Resolve-Path "$PSScriptRoot\..\..\..").Path
function Start-Lamhix([string]$Exe, [string]$Log) {
    Get-Process lamhix -ErrorAction SilentlyContinue | Stop-Process -Force
    # Let the old one release its single-instance pipe, or the new one just hands over.
    Start-Sleep 1
    $env:LAMHIX_SETTINGS = "$Root\scripts\test\settings.toml"
    $env:RUST_LOG = "lamhix=debug,lamhix_core=info"
    Start-Process -FilePath $Exe -ArgumentList "--hidden" -RedirectStandardError $Log -WindowStyle Hidden
    Start-Sleep 6   # apps, icons, rates, bookmarks and the file index load
}
function Save-LamhixWindow([string]$Out) {
    $h = (Get-Process lamhix | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle
    $r = New-Object LamhixTestWin+R
    [LamhixTestWin]::GetWindowRect($h, [ref]$r) | Out-Null
    $bmp = New-Object System.Drawing.Bitmap(($r.Rt - $r.L)), (($r.B - $r.T))
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
    $bmp.Save($Out)
}
# Show Lamhix with $Query typed, then press $Keys (SendKeys syntax) if given.
function Send-Lamhix([string]$Exe, [string]$Query, [string]$Keys) {
    & $Exe search $Query
    Start-Sleep -Milliseconds 700
    if ($Keys) { [System.Windows.Forms.SendKeys]::SendWait($Keys); Start-Sleep -Milliseconds 500 }
}
