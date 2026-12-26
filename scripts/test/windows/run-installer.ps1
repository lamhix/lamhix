# The installer, the way people meet it: its pages one after another, an update while
# Lamhix runs, and uninstalling. It installs for real, for you only, and puts back what your
# own Lamhix had: starting at login, the links of the store, and running (about a minute;
# its windows open and close by themselves).
# Needs Inno Setup 6 (or its ISCC.exe in $env:ISCC) and a release build.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-installer.ps1
param([string]$Out = "", [string]$Dist = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Out) { $Out = "$Root\target\test-shots" }
if (-not $Dist) { $Dist = "$Root\target\test-installer" }
New-Item -ItemType Directory -Force $Out, $Dist | Out-Null
$release = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release" } else { "$Root\target\release" }
$iscc = @($env:ISCC, "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
    Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { "SKIP Inno Setup 6 isn't here"; exit 0 }

$app = "$env:LOCALAPPDATA\Programs\Lamhix"
$exe = "$app\lamhix.exe"
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Lamhix.lnk"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$links = "HKCU:\Software\Classes\lamhix"
$entry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6C1F0B8E-3D52-4A7B-9E61-2B8F4C7D9A15}_is1"
if (Test-Path $app) { "SKIP Lamhix is installed in $app, and this would remove it"; exit 0 }

$env:LAMHIX_INSTANCE = "test-installer"
$env:LAMHIX_SETTINGS = "$Dist\settings.toml"
$data = "$env:APPDATA\lamhix-test-installer"
Copy-Item "$Root\scripts\test\settings.toml" $env:LAMHIX_SETTINGS -Force
$script:TestExe = $exe

$quiet = "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"

$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Wait-For([scriptblock]$What, [int]$Seconds = 20) {
    $until = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $until) { if (& $What) { return $true }; Start-Sleep -Milliseconds 250 }
    [bool](& $What)
}
function Login-Command { (Get-ItemProperty $run -ErrorAction SilentlyContinue).Lamhix }
function Link-Command { if (Test-Path "$links\shell\open\command") { (Get-Item "$links\shell\open\command").GetValue("") } }
function Running { Get-CimInstance Win32_Process -Filter "Name='lamhix.exe'" | Where-Object { $_.ExecutablePath -eq $exe } }

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System; using System.Collections.Generic; using System.Drawing; using System.Runtime.InteropServices; using System.Text;
public static class Wizard {
  delegate bool Each(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, Each e, IntPtr p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out LamhixRect r);
  [StructLayout(LayoutKind.Sequential)] struct LamhixRect { public int L, T, R, B; }
  static string Name(IntPtr h) { var s = new StringBuilder(200); GetClassName(h, s, 200); return s.ToString(); }
  static string Text(IntPtr h) { var s = new StringBuilder(200); GetWindowText(h, s, 200); return s.ToString(); }
  // The installer of Lamhix, not another one that is open.
  public static IntPtr Find() {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, p) => { if (IsWindowVisible(h) && Name(h) == "TWizardForm" && Text(h).Contains("Lamhix")) found = h; return found == IntPtr.Zero; }, IntPtr.Zero);
    return found;
  }
  static IntPtr Button(IntPtr wizard) {
    IntPtr found = IntPtr.Zero;
    EnumChildWindows(wizard, (h, p) => {
      var text = Text(h).Replace("&", "");
      if (IsWindowVisible(h) && IsWindowEnabled(h) && (text.StartsWith("Next") || text == "Install" || text == "Finish")) found = h;
      return found == IntPtr.Zero;
    }, IntPtr.Zero);
    return found;
  }
  // What the button that goes on says, or nothing.
  public static string Next(IntPtr wizard) { var b = Button(wizard); return b == IntPtr.Zero ? "" : Text(b).Replace("&", ""); }
  public static void Press(IntPtr wizard) { PostMessage(Button(wizard), 0xF5, IntPtr.Zero, IntPtr.Zero); }
  public static void Save(IntPtr h, string file) {
    LamhixRect r; GetWindowRect(h, out r);
    using (var bmp = new Bitmap(r.R - r.L, r.B - r.T)) {
      using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); }
      bmp.Save(file);
    }
  }
}
'@

# What there is of your own Lamhix.
$login = Login-Command
$link = Link-Command
$own = @(Get-CimInstance Win32_Process -Filter "Name='lamhix.exe'" | Select-Object ExecutablePath)

try {
    if (-not (Test-Path "$Root\THIRD-PARTY-LICENSES.txt")) {
        cargo run -q -p licenses --locked --manifest-path "$Root\Cargo.toml" -- "$Root\THIRD-PARTY-LICENSES.txt"
        if ($LASTEXITCODE) { throw "the licenses of the libraries could not be written" }
    }
    foreach ($version in "9.0.0", "9.0.1") {
        & $iscc /Q "/DAppVersion=$version" "/DSource=$release" "/O$Dist" "$Root\packaging\windows\lamhix.iss"
        if ($LASTEXITCODE) { throw "the installer could not be built" }
    }

    # Page by page.
    Start-Process "$Dist\lamhix-9.0.0-windows-x64-setup.exe"
    $pages = 0
    $done = $false
    while (-not $done -and $pages -lt 8) {
        if (-not (Wait-For { ([Wizard]::Find()) -ne [IntPtr]::Zero -and [Wizard]::Next([Wizard]::Find()) } 30)) { break }
        Start-Sleep -Milliseconds 600
        $wizard = [Wizard]::Find()
        $button = [Wizard]::Next($wizard)
        $pages++
        [Wizard]::Save($wizard, "$Out\installer-$pages.png")
        $done = $button -eq "Finish"
        [Wizard]::Press($wizard)
        Start-Sleep -Milliseconds 600
    }
    Result "the pages" $done "$pages of them, installer-1.png and on"
    $files = "lamhix.exe", "LICENSE.txt", "THIRD-PARTY-LICENSES.txt", "unins000.exe"
    Result "files" (-not ($files | Where-Object { -not (Test-Path "$app\$_") })) $app
    Result "start menu" (Test-Path $menu) $menu
    Result "in the list of apps" ((Get-ItemProperty $entry -ErrorAction SilentlyContinue).DisplayVersion -eq "9.0.0") "with its version"
    Result "starts at login" ((Login-Command) -eq "`"$exe`" --hidden") (Login-Command)
    Result "links of the store" ((Link-Command) -eq "`"$exe`" `"%1`"") (Link-Command)
    Result "opens at the end" (Wait-For { (Get-TestLamhix | Where-Object { $_.MainWindowHandle -ne 0 }) }) "installer-lamhix.png"
    Start-Sleep 2
    if (Get-TestLamhix) { Save-LamhixWindow "$Out\installer-lamhix.png" }

    # As `updater.rs` does it, while Lamhix runs, after starting at login was turned off.
    Start-Process $exe "autostart", "off" -Wait -WindowStyle Hidden
    $before = @(Running).ProcessId
    $setup = Start-Process "$Dist\lamhix-9.0.1-windows-x64-setup.exe" $quiet -PassThru
    # Not -Wait: that would wait for the Lamhix it starts, too.
    $null = $setup.Handle
    $setup.WaitForExit(60000) | Out-Null
    Result "an update" ($setup.ExitCode -eq 0 -and (Get-ItemProperty $entry -ErrorAction SilentlyContinue).DisplayVersion -eq "9.0.1") "the installer says $($setup.ExitCode)"
    $restarted = Wait-For { $now = @(Running); $now.Count -eq 1 -and $now[0].ProcessId -notin $before -and $now[0].CommandLine -match "--hidden --updated" }
    Result "starts again after it" $restarted "$(@(Running).CommandLine)"
    Result "login stays off" (-not (Login-Command)) "it was turned off in Lamhix"

    Start-Process "$app\unins000.exe" $quiet -Wait
    Result "uninstalls" (Wait-For { -not (Test-Path $app) -and -not (Running) }) "the folder is gone, and it closed"
    Result "leaves no menu entry" (-not (Test-Path $menu)) $menu
    Result "leaves no links" (-not (Test-Path $links)) "$(Link-Command)"
    Result "off the list of apps" (-not (Test-Path $entry)) ""

    # Installed without starting at login, which is then turned on in Lamhix.
    $setup = Start-Process "$Dist\lamhix-9.0.0-windows-x64-setup.exe" ($quiet + '/MERGETASKS="!autostart"') -PassThru
    $null = $setup.Handle
    $setup.WaitForExit(60000) | Out-Null
    Result "not at login" ((Test-Path $exe) -and -not (Login-Command)) "when that is not ticked"
    # winget installs this way: it is no update, so the tour comes.
    $first = Wait-For { $now = @(Running); $now.Count -eq 1 -and $now[0].CommandLine -match "--hidden" -and $now[0].CommandLine -notmatch "--updated" }
    Result "a silent first install" $first "$(@(Running).CommandLine)"
    Start-Process $exe "autostart", "on" -Wait -WindowStyle Hidden
    $on = Login-Command
    Start-Process "$app\unins000.exe" $quiet -Wait
    Wait-For { -not (Test-Path $app) } | Out-Null
    Result "leaves no login entry" ($on -and -not (Login-Command)) "it was turned on in Lamhix"
}
finally {
    # Nothing of the test stays, whatever happened.
    if (Test-Path "$app\unins000.exe") {
        Start-Process "$app\unins000.exe" $quiet -Wait
        Wait-For { -not (Test-Path $app) } | Out-Null
    }
    Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
    if ($login) { Set-ItemProperty $run Lamhix $login } else { Remove-ItemProperty $run Lamhix -ErrorAction SilentlyContinue }
    if ($link) {
        New-Item -Force "$links\shell\open\command" | Out-Null
        Set-Item $links "URL:Lamhix"
        Set-ItemProperty $links "URL Protocol" ""
        Set-Item "$links\shell\open\command" $link
    }
    # Uninstalling closes every Lamhix.
    "LAMHIX_INSTANCE", "LAMHIX_SETTINGS" | ForEach-Object { Remove-Item "Env:$_" -ErrorAction SilentlyContinue }
    foreach ($copy in $own) {
        if (-not (Get-Process lamhix -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $copy.ExecutablePath })) {
            Start-Process $copy.ExecutablePath "--hidden"
        }
    }
}
if ($script:fails) { exit 1 }
