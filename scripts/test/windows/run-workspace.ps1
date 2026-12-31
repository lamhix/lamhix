param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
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
function Close-Window($Handle) { [LamhixTestMove]::PostMessageW($Handle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
function Test-Near([string]$Got, [int[]]$Want) {
    $parts = $Got -split ',' | ForEach-Object { [int]$_ }
    -not (0..3 | Where-Object { [math]::Abs($parts[$_] - $Want[$_]) -gt 3 })
}

$one, $two = "zq-one", "zq-two" | ForEach-Object { (New-Item -ItemType Directory -Force "$Root\target\$_").FullName }
$calc = (New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items() |
    Where-Object { $_.Path -like "Microsoft.WindowsCalculator*" } | Select-Object -First 1
if ($calc -and [LamhixTestMove]::Find($calc.Name) -ne [IntPtr]::Zero) { $calc = $null }
Start-Part "workspace"
$work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$displays = @([System.Windows.Forms.Screen]::AllScreens | Sort-Object { $_.Bounds.X }, { $_.Bounds.Y })
$main = 1 + [array]::IndexOf(@($displays | ForEach-Object { $_.Primary }), $true)
try {
    explorer $one
    Wait-For { [LamhixTestMove]::Find("zq-one") -ne [IntPtr]::Zero } | Out-Null
    Start-Sleep -Milliseconds 700
    Open-Lamhix "ws zqall" "{ENTER}"; Start-Sleep -Milliseconds 700
    Save-LamhixWindow "$Out\workspace-saved.png"
    $saved = (Get-Settings)
    Result "save" ($saved -match '(?m)^zqall = \[' -and $saved -match 'folder = .*target[/\\]+zq-one') "workspace-saved.png shows it in the list"
    Hide-Lamhix

    $spots = "  { app = `"File Explorer`", folder = '$one', display = $main, at = [0, 0, 50, 100] },`n" +
        "  { app = `"File Explorer`", folder = '$two', display = $main, at = [50, 0, 50, 60] },`n"
    if ($calc) { $spots += "  { app = `"$($calc.Name)`", display = $main, maximized = true },`n" }
    [IO.File]::AppendAllText($script:TestSettings, "`n", $utf8)
    $text = (Get-Settings) -replace '(?m)^\[workspaces\]', "[workspaces]`nzqmine = [`n$($spots -replace '\$', '$$')]"
    Save-Settings $text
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
    Open-Lamhix "zqmine" "{ENTER}"
    Check "opens what is closed"
    Start-Sleep 3
    Check "and stays"

    $a, $b = [LamhixTestMove]::Find("zq-one"), [LamhixTestMove]::Find("zq-two")
    [LamhixTestMove]::ShowWindow($a, 3) | Out-Null
    Close-Window $b
    if ($calc) { [LamhixTestMove]::ShowWindow([LamhixTestMove]::Find($calc.Name), 6) | Out-Null }
    Start-Sleep -Milliseconds 800
    Open-Lamhix "ws zqmine" "{ENTER}"
    Check "puts them back"
    $same = $a -eq [LamhixTestMove]::Find("zq-one")
    Result "keeps open windows" $same "the folder that was open is the same window"

    Open-Lamhix "ws zqmine" "^k"
    Start-Sleep -Milliseconds 300; Save-LamhixWindow "$Out\workspace-actions.png"
    Send-LamhixKeys "{DOWN}{DOWN}{ENTER}"; Send-LamhixKeys "^a"; Send-LamhixKeys "zqnew"
    Save-LamhixWindow "$Out\workspace-rename.png"
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 300
    $now = (Get-Settings)
    Result "rename" ($now -match '(?m)^zqnew = \[' -and $now -notmatch '(?m)^zqmine = \[') ""
    Open-Lamhix "ws zqnew" "^k"; Send-LamhixKeys "{DOWN}{DOWN}{DOWN}{ENTER}"; Start-Sleep -Milliseconds 300
    $now = (Get-Settings)
    Result "delete" ($now -notmatch 'zqnew' -and $now -match 'zqall') "the other one is still there"
}
finally {
    Hide-Lamhix
    foreach ($title in @("zq-one", "zq-two") + $(if ($calc) { $calc.Name })) {
        $window = [LamhixTestMove]::Find($title)
        if ($window -ne [IntPtr]::Zero) { Close-Window $window }
    }
    Start-Sleep -Milliseconds 500
    Remove-Item "$Root\target\zq-one", "$Root\target\zq-two" -ErrorAction SilentlyContinue
}
Stop-Part
