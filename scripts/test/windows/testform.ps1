# A throwaway window for paste and layout tests: writes its bounds and text to $Out.
# $Least: no side of it can be shorter.
param([string]$Out, [int]$Least = 0)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class LamhixTestDpi { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }
'@
[LamhixTestDpi]::SetProcessDPIAware() | Out-Null
$f = New-Object System.Windows.Forms.Form
$f.Text = "Lamhix Test Window"; $f.Width = 640; $f.Height = 420; $f.StartPosition = "CenterScreen"
$f.MinimumSize = New-Object System.Drawing.Size $Least, $Least
$t = New-Object System.Windows.Forms.TextBox
$t.Multiline = $true; $t.Dock = "Fill"; $t.Font = New-Object System.Drawing.Font("Segoe UI", 14)
$f.Controls.Add($t)
$timer = New-Object System.Windows.Forms.Timer; $timer.Interval = 300
$timer.Add_Tick({ "$($f.Left),$($f.Top),$($f.Width),$($f.Height)`n$($t.Text)" | Set-Content -Encoding utf8 $Out })
$timer.Start()
$f.Add_Shown({ $f.Activate(); $t.Focus() })
[System.Windows.Forms.Application]::Run($f)
