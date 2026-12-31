param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
Start-Part "apps"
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
function Wait-DemoWindow { $there = Wait-For { Get-DemoWindow }; Start-Sleep -Seconds 1; $there }
function Send-Action([int]$Downs, [string]$Shot, [string]$Enter = "{ENTER}") {
    Open-Lamhix "zqdemo" ("^k" + "{DOWN}" * $Downs)
    if ($Shot) { Start-Sleep -Milliseconds 250; Save-LamhixWindow "$Out\$Shot.png" }
    if ($Enter) { Send-LamhixKeys $Enter }
}
try {
    $listed = Wait-For { (New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items() | Where-Object Name -eq "zqdemo" } 15
    if (-not $listed) { throw "Windows doesn't list the test app: run this from a normal terminal" }
    $scans = Get-Count "scanned \d+ apps"
    Open-Lamhix "" "^r"
    [void](Wait-For { (Get-Count "scanned \d+ apps") -gt $scans })
    Open-Lamhix "zqdemo" "{ENTER}"
    $opened = Wait-DemoWindow
    Result "found and opened" $opened "a new Start menu entry"
    if (-not $opened) { throw "the test app isn't in Lamhix's list" }

    Send-Action 2 "apps-actions"
    $gone = Wait-For { -not (Get-Demo) } 9
    Result "quit completely" ($gone -and (Test-Path "$dir\closed.txt")) "its window was asked first, then what stayed was ended"

    Open-Lamhix "zqdemo" "{ENTER}"; Wait-DemoWindow | Out-Null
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

    Open-Lamhix "zqdemo" "^k{UP}{ENTER}"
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
    Hide-Lamhix
    Start-Sleep -Milliseconds 300
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
}
Stop-Part
