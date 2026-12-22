# Workspaces: saves the open windows from the launcher, then brings back a workspace of two
# folders and Calculator after moving one, closing another and minimising the third, and
# checks where each ends up. Only windows it opened are in that workspace. About 40 seconds.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-workspace.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
if (-not ("LamhixTestMove" -as [type])) {
    Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class LamhixTestMove {
  public struct R { public int L, T, Rt, B; }
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool paint);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out R r, int n);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int r, int n);
  // The visible window whose title starts with this.
  public static IntPtr Find(string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      var s = new StringBuilder(300); GetWindowTextW(h, s, 300); int cloaked = 0;
      DwmGetWindowAttribute(h, 14, out cloaked, 4);
      if (cloaked == 0 && IsWindowVisible(h) && s.ToString().StartsWith(title)) { found = h; return false; }
      return true; }, IntPtr.Zero);
    return found;
  }
  public static string Frame(IntPtr h) { R r; DwmGetWindowAttribute(h, 9, out r, 16); return r.L + "," + r.T + "," + (r.Rt - r.L) + "," + (r.B - r.T); }
}
'@
}
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Wait-For([scriptblock]$What, [int]$Seconds = 10) {
    $until = (Get-Date).AddSeconds($Seconds)
    while (-not (& $What) -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 150 }
    [bool](& $What)
}
function Close-Window($Handle) { [LamhixTestMove]::PostMessageW($Handle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
# x, y, width and height within a few pixels.
function Test-Near([string]$Got, [int[]]$Want) {
    $parts = $Got -split ',' | ForEach-Object { [int]$_ }
    -not (0..3 | Where-Object { [math]::Abs($parts[$_] - $Want[$_]) -gt 3 })
}

$one, $two = "zq-one", "zq-two" | ForEach-Object { (New-Item -ItemType Directory -Force "$Root\target\$_").FullName }
$calc = (New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items() |
    Where-Object { $_.Path -like "Microsoft.WindowsCalculator*" } | Select-Object -First 1
# Leave one you have open alone.
if ($calc -and [LamhixTestMove]::Find($calc.Name) -ne [IntPtr]::Zero) { $calc = $null }
Start-Lamhix $Exe "$Out\lamhix-workspace.log"
$utf8 = New-Object Text.UTF8Encoding $false
$work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$displays = @([System.Windows.Forms.Screen]::AllScreens | Sort-Object { $_.Bounds.X }, { $_.Bounds.Y })
$main = 1 + [array]::IndexOf(@($displays | ForEach-Object { $_.Primary }), $true)
try {
    # Save what is open, with one folder among it.
    explorer $one
    Wait-For { [LamhixTestMove]::Find("zq-one") -ne [IntPtr]::Zero } | Out-Null
    Start-Sleep -Milliseconds 700
    Send-Lamhix $Exe "ws zqall" "{ENTER}"; Start-Sleep -Milliseconds 700
    Save-LamhixWindow "$Out\workspace-saved.png"
    $saved = [IO.File]::ReadAllText($script:TestSettings)
    Result "save" ($saved -match '(?m)^zqall = \[' -and $saved -match 'folder = "[^"]*target/zq-one"') "workspace-saved.png shows it in the list"
    & $Exe hide

    # A workspace of this script's own windows.
    $spots = "  { app = `"File Explorer`", folder = '$one', display = $main, at = [0, 0, 50, 100] },`n" +
        "  { app = `"File Explorer`", folder = '$two', display = $main, at = [50, 0, 50, 60] },`n"
    if ($calc) { $spots += "  { app = `"$($calc.Name)`", display = $main, maximized = true },`n" }
    [IO.File]::AppendAllText($script:TestSettings, "`n", $utf8)
    $text = [IO.File]::ReadAllText($script:TestSettings) -replace '(?m)^\[workspaces\]', "[workspaces]`nzqmine = [`n$($spots -replace '\$', '$$')]"
    [IO.File]::WriteAllText($script:TestSettings, $text, $utf8)
    $half = [int]($work.Width / 2)
    $left = $work.X, $work.Y, $half, $work.Height
    $right = ($work.X + $half), $work.Y, ($work.Width - $half), [int]($work.Height * 0.6)
    function Check([string]$When) {
        $script:clock = [Diagnostics.Stopwatch]::StartNew()
        $all = Wait-For {
            $a, $b = [LamhixTestMove]::Find("zq-one"), [LamhixTestMove]::Find("zq-two")
            $a -ne [IntPtr]::Zero -and $b -ne [IntPtr]::Zero -and (Test-Near ([LamhixTestMove]::Frame($a)) $left) -and (Test-Near ([LamhixTestMove]::Frame($b)) $right) -and
                (-not $calc -or [LamhixTestMove]::IsZoomed([LamhixTestMove]::Find($calc.Name)))
        } 15
        $took = [int]$script:clock.ElapsedMilliseconds
        $a, $b = [LamhixTestMove]::Find("zq-one"), [LamhixTestMove]::Find("zq-two")
        Result $When $all "after $took ms: $([LamhixTestMove]::Frame($a)) and $([LamhixTestMove]::Frame($b)), wanted $($left -join ',') and $($right -join ',')"
    }
    Send-Lamhix $Exe "zqmine" "{ENTER}"
    Check "opens what is closed"
    Start-Sleep 3
    # Still there once the apps are done moving their windows themselves.
    Check "and stays"

    $a, $b = [LamhixTestMove]::Find("zq-one"), [LamhixTestMove]::Find("zq-two")
    [LamhixTestMove]::ShowWindow($a, 3) | Out-Null
    Close-Window $b
    if ($calc) { [LamhixTestMove]::ShowWindow([LamhixTestMove]::Find($calc.Name), 6) | Out-Null }
    Start-Sleep -Milliseconds 800
    Send-Lamhix $Exe "ws zqmine" "{ENTER}"
    Check "puts them back"
    $same = $a -eq [LamhixTestMove]::Find("zq-one")
    Result "keeps open windows" $same "the folder that was open is the same window"

    # The actions: rename, then delete.
    Send-Lamhix $Exe "ws zqmine" "^k"
    Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\workspace-actions.png"
    Send-LamhixKeys "{DOWN}{DOWN}{ENTER}"; Send-LamhixKeys "^a"; Send-LamhixKeys "zqnew"
    Save-LamhixWindow "$Out\workspace-rename.png"
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 300
    $now = [IO.File]::ReadAllText($script:TestSettings)
    Result "rename" ($now -match '(?m)^zqnew = \[' -and $now -notmatch '(?m)^zqmine = \[') ""
    Send-Lamhix $Exe "ws zqnew" "^k"; Send-LamhixKeys "{DOWN}{DOWN}{DOWN}{ENTER}"; Start-Sleep -Milliseconds 300
    $now = [IO.File]::ReadAllText($script:TestSettings)
    Result "delete" ($now -notmatch 'zqnew' -and $now -match 'zqall') "the other one is still there"
}
finally {
    & $Exe hide
    foreach ($title in @("zq-one", "zq-two") + $(if ($calc) { $calc.Name })) {
        $window = [LamhixTestMove]::Find($title)
        if ($window -ne [IntPtr]::Zero) { Close-Window $window }
    }
    Get-TestLamhix | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    Remove-Item "$Root\target\zq-one", "$Root\target\zq-two" -ErrorAction SilentlyContinue
}
Get-Content "$Out\lamhix-workspace.log" | Select-String "lamhix::workspace\]" | ForEach-Object { $_.Line -replace '^\[[^ ]* ', '[' }
if ($script:fails) { exit 1 }
