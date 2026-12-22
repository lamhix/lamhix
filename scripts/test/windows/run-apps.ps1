# Quit, restart, force quit and uninstall from the action panel, on an app this script makes:
# it stays in the background when its window closes, or asks before closing. It gets a Start
# menu entry and an uninstaller that only writes a file; both are removed at the end.
# "Run as administrator" makes Windows ask you, so try that by hand. About a minute.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-apps.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-26} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Wait-For([scriptblock]$What, [int]$Seconds = 10) {
    $until = (Get-Date).AddSeconds($Seconds)
    while (-not (& $What) -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 100 }
    [bool](& $What)
}

$dir = (New-Item -ItemType Directory -Force "$Root\target\zq-app").FullName
$app = "$dir\zqdemo.exe"
Get-Process zqdemo -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app } | Stop-Process -Force
Remove-Item "$dir\*" -Force -ErrorAction SilentlyContinue
Add-Type -OutputAssembly $app -OutputType WindowsApplication -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System; using System.IO; using System.Windows.Forms;
static class P {
  [STAThread] static void Main(string[] a) {
    string dir = AppDomain.CurrentDomain.BaseDirectory;
    if (a.Length > 0 && a[0] == "--uninstall") { File.WriteAllText(dir + "uninstalled.txt", string.Join(" ", a)); return; }
    var f = new Form { Text = "zqdemo window", Width = 420, Height = 200 };
    f.FormClosing += (s, e) => {
      // While this file is there it asks, as an editor with unsaved work would.
      if (File.Exists(dir + "asks.txt")) { File.WriteAllText(dir + "asked.txt", ""); e.Cancel = true; }
    };
    f.FormClosed += (s, e) => File.WriteAllText(dir + "closed.txt", "");
    f.Show();
    Application.Run();
  }
}
'@
$menu = [Environment]::GetFolderPath("Programs")
$link = "$menu\zqdemo.lnk"
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($link); $shortcut.TargetPath = $app; $shortcut.Save()
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\zqdemo"
New-Item $key -Force | Out-Null
Set-ItemProperty $key DisplayName "zqdemo 1.0"
Set-ItemProperty $key InstallLocation $dir
Set-ItemProperty $key UninstallString "`"$app`" --uninstall /all"

function Get-Demo { Get-Process zqdemo -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app } }
function Get-DemoWindow { Get-Demo | Where-Object { $_.MainWindowTitle -eq "zqdemo window" } }
# Waits for its window, and for it to have come to the front, or it would cover Lamhix.
function Wait-DemoWindow { $there = Wait-For { Get-DemoWindow }; Start-Sleep -Seconds 1; $there }
# Opens the actions of the app and goes to one, by where it is in the list.
# While it runs: Open, Run as administrator, Quit completely, Restart, Force quit.
function Send-Action([int]$Downs, [string]$Shot, [string]$Enter = "{ENTER}") {
    Send-Lamhix $Exe "zqdemo" ("^k" + "{DOWN}" * $Downs)
    if ($Shot) { Start-Sleep -Milliseconds 250; Save-LamhixWindow "$Out\$Shot.png" }
    if ($Enter) { Send-LamhixKeys $Enter }
}
try {
    # Windows adds it to its list of apps a moment later.
    $listed = Wait-For { (New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items() | Where-Object Name -eq "zqdemo" } 15
    if (-not $listed) { throw "Windows doesn't list the test app: run this from a normal terminal" }
    Start-Lamhix $Exe "$Out\lamhix-apps.log"
    Send-Lamhix $Exe "zqdemo" "{ENTER}"
    $opened = Wait-DemoWindow
    Result "found and opened" $opened "a new Start menu entry"
    if (-not $opened) { throw "the test app isn't in Lamhix's list" }

    Send-Action 2 "apps-actions"
    $gone = Wait-For { -not (Get-Demo) } 9
    Result "quit completely" ($gone -and (Test-Path "$dir\closed.txt")) "its window was asked first, then what stayed was ended"

    Send-Lamhix $Exe "zqdemo" "{ENTER}"; Wait-DemoWindow | Out-Null
    $before = (Get-Demo).Id
    Send-Action 3
    $again = Wait-For { $now = Get-DemoWindow; $now -and $now.Id -ne $before } 12
    Start-Sleep -Seconds 1
    Result "restart" $again "it runs again, as another process"

    New-Item "$dir\asks.txt" -Force | Out-Null
    $before = (Get-Demo).Id
    Send-Action 2
    $asked = Wait-For { Test-Path "$dir\asked.txt" } 5
    Start-Sleep -Seconds 6
    Result "unsaved work is safe" ($asked -and (Get-Demo).Id -eq $before) "an app that asks stays open"

    Send-Action 4 "" "{ENTER}"
    Start-Sleep -Milliseconds 300
    Save-LamhixWindow "$Out\apps-force.png"
    $waits = [bool](Get-Demo)
    Send-LamhixKeys "{ENTER}"
    Result "force quit" ($waits -and (Wait-For { -not (Get-Demo) } 5)) "only on the second Enter"

    Send-Lamhix $Exe "zqdemo" "^k{UP}{ENTER}"
    Start-Sleep -Milliseconds 300
    Save-LamhixWindow "$Out\apps-uninstall.png"
    $waits = -not (Test-Path "$dir\uninstalled.txt")
    Send-LamhixKeys "{ENTER}"
    $ran = Wait-For { Test-Path "$dir\uninstalled.txt" } 5
    $with = if ($ran) { Get-Content "$dir\uninstalled.txt" }
    Result "uninstall" ($waits -and $with -eq "--uninstall /all") "only on the second Enter; started with: $with"
} finally {
    Get-Demo | Stop-Process -Force
    Remove-Item $link, $key -Force -ErrorAction SilentlyContinue
    & $Exe hide
    Get-TestLamhix | Stop-Process -Force
    Start-Sleep -Milliseconds 300
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
}
Get-Content -Encoding utf8 "$Out\lamhix-apps.log" | Select-String "app_control|WARN|ERROR" | ForEach-Object { $_.Line -replace "^\[\S+ ", "[" }
exit $script:fails
