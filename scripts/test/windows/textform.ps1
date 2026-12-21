# A window with text that can't be selected, for run-screentext.ps1: small English, Arabic on
# a dark background, and both in one line. (Arabic by code: Windows PowerShell reads this
# file as ANSI.) Closes by itself after a minute and a half.
param([string]$Ready)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace W -Name Dpi -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[W.Dpi]::SetProcessDPIAware() | Out-Null
function From-Codes([int[]]$Codes) { [string]::new([char[]]$Codes) }
$hello = From-Codes 0x645,0x631,0x62D,0x628,0x627,0x20,0x647,0x630,0x627,0x20,0x646,0x635,0x20,0x639,0x631,0x628,0x64A
$open = From-Codes 0x627,0x641,0x62A,0x62D,0x20,0x628,0x631,0x646,0x627,0x645,0x62C
$now = From-Codes 0x627,0x644,0x622,0x646
$form = New-Object Windows.Forms.Form -Property @{ Text = "Lamhix text test"; StartPosition = "Manual"; FormBorderStyle = "None"; TopMost = $true; BackColor = "White"; Location = "200,150"; Size = "700,240" }
function Line([int]$Top, [string]$Text, [single]$Size, [string]$Fore, [string]$Back, [bool]$Right) {
    $label = New-Object Windows.Forms.Label -Property @{ Text = $Text; Left = 0; Top = $Top; Width = 700; Height = 60; Font = (New-Object Drawing.Font "Segoe UI", $Size); ForeColor = $Fore; BackColor = $Back; TextAlign = "MiddleLeft"; Padding = "20,0,20,0" }
    if ($Right) { $label.RightToLeft = "Yes" }
    $form.Controls.Add($label)
}
Line 10 "Error: connection refused (port 3000)" 9 "Black" "White" $false
Line 80 $hello 12 "White" "#1E1E1E" $true
Line 150 "$open Visual Studio $now" 12 "Black" "White" $true
$form.Add_Shown({ [IO.File]::WriteAllText($Ready, "$hello`n$open Visual Studio $now") })
$timer = New-Object Windows.Forms.Timer -Property @{ Interval = 90000 }
$timer.Add_Tick({ $form.Close() }); $timer.Start()
[Windows.Forms.Application]::Run($form)
