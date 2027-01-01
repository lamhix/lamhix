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
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (Test-Path $Exe) { $Exe = (Resolve-Path $Exe).Path }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force "$Out\bin" | Out-Null
$log = "$Out\lamhix.log"
$data = "$env:APPDATA\lamhix-test"
$aiPort = 18766
$Clip = [System.Windows.Forms.Clipboard]
$utf8 = New-Object Text.UTF8Encoding $false
$script:fails = 0
$script:logStart = 0

function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-5} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Skip([string]$Name, [string]$Why) { "{0,-5} {1,-22} {2}" -f "SKIP", $Name, $Why }
function Look([string]$Name, [string]$At) { "{0,-5} {1,-22} {2}" -f "LOOK", $Name, $At }
function Wait-For([scriptblock]$What, [double]$Seconds = 10) {
    $until = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $until) { if (& $What) { return $true }; Start-Sleep -Milliseconds 150 }
    [bool](& $What)
}

function Read-Log([string]$Of = $log) {
    if (-not (Test-Path $Of)) { return "" }
    $stream = New-Object IO.FileStream $Of, "Open", "Read", "ReadWrite"
    if ($Of -eq $log) { [void]$stream.Seek($script:logStart, "Begin") }
    $text = (New-Object IO.StreamReader $stream, ([Text.Encoding]::UTF8)).ReadToEnd()
    $stream.Close()
    $text -replace "`r", ""
}
function Test-Log([string]$Pattern) { (Read-Log) -match "(?m)$Pattern" }
function Get-Last([string]$Pattern) { "$(@((Read-Log) -split "`n" -match $Pattern)[-1])" -replace '^\[[^\]]*\] ', '' }
function Get-Count([string]$Pattern) { [regex]::Matches((Read-Log), $Pattern).Count }
function Get-Rows([string]$Query, [string]$Of = $log) {
    $mark = "results for `"$Query`": "
    $line = @((Read-Log $Of) -split "`n" | Where-Object { $_.Contains($mark) })[-1]
    if ($line) { $line.Substring($line.IndexOf($mark) + $mark.Length) } else { "" }
}

function Get-Settings { [IO.File]::ReadAllText($script:TestSettings) }
function Test-Settings([string]$Line) { (Get-Content $script:TestSettings -Encoding UTF8) -contains $Line }
function Save-Settings([string]$Text) { [IO.File]::WriteAllText($script:TestSettings, $Text, $utf8) }
function Set-Setting([string]$Line) {
    $name = [regex]::Escape(($Line -split " = ")[0])
    Save-Settings ("$Line`n" + ((Get-Settings) -replace "(?m)^$name = .*\r?\n", ""))
}
function Set-UsualFiles {
    $script:TestSettings = "$Root\target\test-settings.toml"
    Copy-Item "$Root\scripts\test\settings.toml" $script:TestSettings -Force
    foreach ($folder in "scripts", "extensions") {
        if (Test-Path "$Root\target\$folder") { Remove-Item -Recurse -Force "$Root\target\$folder" }
    }
    New-Item -ItemType Directory "$Root\target\scripts", "$Root\target\extensions\hello" | Out-Null
    Copy-Item "$Root\scripts\test\scripts\*.ps1" "$Root\target\scripts"
    Copy-Item "$Root\crates\lamhix-core\src\plugins\hello\*" "$Root\target\extensions\hello"
}

function Use-Copy([string]$Path = $Exe, [string]$Instance = "test", [string]$Settings = "$Root\target\test-settings.toml", [string]$Keys = "^%+{F11}") {
    $script:TestExe = $Path; $script:TestSettings = $Settings; $script:OpenKeys = $Keys
    $env:LAMHIX_INSTANCE = $Instance; $env:LAMHIX_SETTINGS = $Settings
}
function Get-TestLamhix { Get-Process lamhix -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $script:TestExe } }
function Stop-Lamhix { Get-TestLamhix | Stop-Process -Force; Start-Sleep 1 }
function Start-Lamhix([string]$To = $log, [string]$Name = "Desk") {
    $env:LAMHIX_NAME = $Name
    $env:LAMHIX_BIND = "127.0.0.1"
    $env:OLLAMA_HOST = "127.0.0.1:$aiPort"
    $env:RUST_LOG = "lamhix=debug,lamhix_core=info,lamhix_link=debug"
    $path = $env:PATH
    $env:PATH = "$Out\bin;$path"
    if ($To -eq $log) { $script:logStart = 0 }
    foreach ($try in 1..3) {
        $started = Start-Process $env:ComSpec -ArgumentList "/c `"`"$script:TestExe`" --hidden 2>`"$To`"`"" -WindowStyle Hidden -PassThru
        Start-Sleep 1
        if (-not $started.HasExited) { break }
        Write-Warning "Lamhix ended at once; starting it again"
    }
    $env:PATH = $path
    [void](Wait-For { (Read-Log $To) -match "scanned \d+ apps" } 12)
    Start-Sleep 1
}
function Start-Part([string]$Name) {
    $script:part = $Name
    Use-Copy
    if ($env:LAMHIX_TEST_RUN -and (Get-TestLamhix)) {
        Hide-Lamhix; Set-UsualFiles
        $script:logStart = (Get-Item $log).Length
        return
    }
    Stop-Lamhix
    if (Test-Path $data) { Get-ChildItem $data -Exclude ffmpeg | Remove-Item -Recurse -Force }
    Set-UsualFiles; Start-Lamhix
    Copy-Item $log "$Out\lamhix-start.log"
}
function Stop-Part {
    Use-Copy; Hide-Lamhix
    [IO.File]::WriteAllText("$Out\lamhix-$script:part.log", (Read-Log), $utf8)
    if (-not $env:LAMHIX_TEST_RUN) { Stop-Lamhix }
    exit [int]($script:fails -gt 0)
}
function Copy-Another {
    $path = "$Root\target\another\lamhix.exe"
    New-Item -ItemType Directory -Force "$Root\target\another" | Out-Null
    Get-Process lamhix -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $path } | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    Copy-Item $Exe $path -Force
    $path
}

function Test-LamhixInFront {
    $front = 0
    [LamhixTestWin]::GetWindowThreadProcessId([LamhixTestWin]::GetForegroundWindow(), [ref]$front) | Out-Null
    [bool](Get-TestLamhix | Where-Object { $_.Id -eq $front })
}
function Hide-Lamhix { & $script:TestExe hide }
function Open-Lamhix([string]$Query, [string]$Keys) {
    Hide-Lamhix
    [System.Windows.Forms.SendKeys]::SendWait($script:OpenKeys)
    Start-Sleep -Milliseconds 400
    & $script:TestExe search $Query
    Start-Sleep -Milliseconds 700
    if ($Keys) { Send-LamhixKeys $Keys; Start-Sleep -Milliseconds 200 }
}
function Open-Setting([string]$Name) {
    Open-Lamhix "" "^,"; Start-Sleep -Milliseconds 400
    Send-LamhixKeys $Name; Start-Sleep -Milliseconds 300
    Send-LamhixKeys "{ENTER}"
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
function Use-LamhixMouse([int]$X, [int]$Y, [int]$ToX = $X, [int]$ToY = $Y, [int]$Times = 1, [int]$WheelUp = 0) {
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
    for ($turn = 0; $turn -lt $WheelUp; $turn++) { [LamhixTestWin]::mouse_event(2048, 0, 0, 120, [UIntPtr]::Zero); Start-Sleep -Milliseconds 20 }
    Start-Sleep -Milliseconds 300
    [System.Windows.Forms.Cursor]::Position = $before
}
function Test-ArrowBack {
    Use-LamhixMouse 26 31; Send-LamhixKeys "6*7"; Start-Sleep -Milliseconds 300
    Save-LamhixWindow "$Out\$script:part-arrow.png"
    Result "the arrow back" ((Read-Log) -match '(?s)back with the arrow.*results for "6\*7": 42') "to the search"
}
function Set-Pointer([int]$X, [int]$Y) { [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point $X, $Y; Start-Sleep -Milliseconds 80 }

function Save-Picture([string]$To, [int]$X, [int]$Y, [int]$Width, [int]$Height) {
    $picture = New-Object System.Drawing.Bitmap $Width, $Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($X, $Y, 0, 0, $picture.Size)
    $picture.Save($To); $picture.Dispose()
}
function Save-LamhixWindow([string]$To) {
    $window = (Get-TestLamhix | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle
    if (-not $window) { Write-Warning "no picture for $To`: Lamhix isn't open"; return }
    $r = New-Object LamhixTestWin+R
    [LamhixTestWin]::GetWindowRect($window, [ref]$r) | Out-Null
    Save-Picture $To $r.L $r.T ($r.Rt - $r.L) ($r.B - $r.T)
}
function Save-Screen([string]$To) {
    $all = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    Save-Picture $To $all.X $all.Y $all.Width $all.Height
}

function Start-Form([int]$Least = 0) {
    $script:formState = "$Out\form-$script:part.txt"
    if (Test-Path $script:formState) { Remove-Item $script:formState }
    $script:form = Start-Process powershell -PassThru -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\testform.ps1`" -Out `"$script:formState`" -Least $Least"
    [void](Wait-For { Test-Path $script:formState })
    $script:formWindow = (Get-Process -Id $script:form.Id).MainWindowHandle
    Focus-Form
}
function Focus-Form {
    [LamhixTestWin]::SetForegroundWindow($script:formWindow) | Out-Null; Start-Sleep -Milliseconds 300
    if ([LamhixTestWin]::GetForegroundWindow() -ne $script:formWindow) { throw "The test window is not in front; stopping before any key is pressed." }
}
function Read-Form {
    foreach ($try in 1..10) {
        $lines = @(Get-Content $script:formState -Encoding UTF8 -ErrorAction SilentlyContinue)
        if ($lines.Count -gt 1) { break }
        Start-Sleep -Milliseconds 100
    }
    $lines
}
function Get-FormText { ((Read-Form | Select-Object -Skip 1) -join " ").Trim() }
function Stop-Form { Stop-Process -Id $script:form.Id -Force -ErrorAction SilentlyContinue }
function Send-Keys([string]$Keys) { [System.Windows.Forms.SendKeys]::SendWait($Keys); Start-Sleep -Milliseconds 900 }

function Find-Python { if ((python --version 2>$null) -match "^Python 3") { (Get-Command python).Source } }
function Wait-Port([int]$Port) {
    [void](Wait-For { $socket = New-Object Net.Sockets.TcpClient; try { $socket.Connect("127.0.0.1", $Port); $true } catch { $false } finally { $socket.Dispose() } } 10)
}
function Start-MadeUpAI {
    $script:asked = "$Out\ai-asked.jsonl"
    [IO.File]::WriteAllText($script:asked, "")
    $python = Find-Python; $answers = "$Root\scripts\test\ai.py"
    $script:madeUpAI = Start-Process $python -PassThru -WindowStyle Hidden -ArgumentList "`"$answers`" serve $aiPort `"$script:asked`""
    Wait-Port $aiPort
    [IO.File]::WriteAllText("$Out\bin\claude.cmd", "@`"$python`" `"$answers`" claude `"$script:asked`" %*`r`n")
}
function Stop-MadeUpAI {
    Stop-Process -Id $script:madeUpAI.Id -ErrorAction SilentlyContinue
    if (Test-Path "$Out\bin\claude.cmd") { Remove-Item "$Out\bin\claude.cmd" }
}
function Get-Answers { Get-Count "the AI answered: " }
function Wait-Answer([int]$Count) { [void](Wait-For { (Get-Answers) -ge $Count }); Start-Sleep -Milliseconds 500 }
function Get-LastAsked { Get-Content $script:asked -Tail 1 -Encoding UTF8 }
