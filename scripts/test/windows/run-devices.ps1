# Copying between computers, with two copies of Lamhix on this one ("Desk" and "Laptop"),
# which talk over 127.0.0.1 only. Pairs them by code, copies text, looks at the two lists,
# pastes, and checks what must not be sent. Laptop neither records nor sends, as both copies
# see the same clipboard. Takes about a minute and a half.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-devices.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Clip = [System.Windows.Forms.Clipboard]
$copiedBefore = $Clip::GetText()
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-24} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}

# The second copy is its own file, so it can be told from the first.
New-Item -ItemType Directory -Force "$Root\target\second" | Out-Null
$secondExe = "$Root\target\second\lamhix.exe"
Get-Process lamhix -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $secondExe } | Stop-Process -Force
Start-Sleep -Milliseconds 500
Copy-Item $Exe $secondExe -Force
$desk = @{ Exe = (Resolve-Path $Exe).Path; Name = "Desk"; Instance = "test"; Keys = "^%+{F11}"; Settings = "$Root\target\test-settings.toml"; Log = "$Out\lamhix-desk.log" }
$laptop = @{ Exe = $secondExe; Name = "Laptop"; Instance = "test2"; Keys = "^%+{F10}"; Settings = "$Root\target\test-settings-2.toml"; Log = "$Out\lamhix-laptop.log" }
foreach ($one in $desk, $laptop) {
    $one.Data = "$env:APPDATA\lamhix-$($one.Instance)"
    Remove-Item "$($one.Data)\devices.json", "$($one.Data)\clipboard*.json" -ErrorAction SilentlyContinue
}
$base = [IO.File]::ReadAllText("$Root\scripts\test\settings.toml")
[IO.File]::WriteAllText($desk.Settings, $base)
[IO.File]::WriteAllText($laptop.Settings, (($base -replace "F11", "F10" -replace "clipboard_history = true", "clipboard_history = false`nshare_copies = false")))
$env:LAMHIX_BIND = "127.0.0.1"

# Which copy the shared helpers and the program's own commands are about.
function Use-Copy($One) { $script:TestExe = $One.Exe; $env:LAMHIX_INSTANCE = $One.Instance; $env:LAMHIX_SETTINGS = $One.Settings; $env:LAMHIX_NAME = $One.Name }
function Start-Copy($One) {
    Use-Copy $One
    $env:RUST_LOG = "lamhix=debug,lamhix_core=info,lamhix_link=debug"
    Start-Process -FilePath $One.Exe -ArgumentList "--hidden" -RedirectStandardError $One.Log -WindowStyle Hidden
}
function Stop-Copy($One) { Use-Copy $One; Get-TestLamhix | Stop-Process -Force; Start-Sleep -Milliseconds 500 }
function Open-Copy($One, [string]$Query, [string]$Keys) {
    foreach ($other in $desk, $laptop) { Use-Copy $other; & $other.Exe hide }
    Use-Copy $One
    [System.Windows.Forms.SendKeys]::SendWait($One.Keys); Start-Sleep -Milliseconds 400
    & $One.Exe search $Query; Start-Sleep -Milliseconds 600
    if ($Keys) { Send-LamhixKeys $Keys }
}
function Read-Log($One) {
    $stream = New-Object IO.FileStream $One.Log, "Open", "Read", "ReadWrite"
    $text = (New-Object IO.StreamReader $stream, ([Text.Encoding]::UTF8)).ReadToEnd(); $stream.Close(); $text
}
# Wait for the log to say something new, at most $Seconds.
function Wait-Log($One, [string]$Pattern, [int]$From = 0, [double]$Seconds = 6) {
    for ($i = 0; $i -lt $Seconds * 5; $i++) {
        $text = Read-Log $One
        if ($text.Length -gt $From -and $text.Substring($From) -match $Pattern) { return $true }
        Start-Sleep -Milliseconds 200
    }
    $false
}
function Last-Results($One) { $all = [regex]::Matches((Read-Log $One), "results for .*"); if ($all.Count) { $all[$all.Count - 1].Value.Trim() } }
# Put text on the clipboard as a password manager does.
function Copy-Secret([string]$Text) {
    $data = New-Object System.Windows.Forms.DataObject
    $data.SetText($Text)
    $data.SetData("ExcludeClipboardContentFromMonitorProcessing", (New-Object IO.MemoryStream (,[byte[]](1, 0, 0, 0))))
    $Clip::SetDataObject($data, $true)
}
# What Laptop has from Desk, newest first.
function Received {
    $file = Get-ChildItem $laptop.Data -Filter "clipboard-*.json" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($file) { [IO.File]::ReadAllText($file.FullName) } else { "" }
}

try {
    foreach ($one in $desk, $laptop) { Stop-Copy $one; Start-Copy $one }
    Start-Sleep 6

    # Alone: no second list, no commands about other computers.
    Open-Copy $desk "paste from other" ""
    Result "alone, no command" ((Last-Results $desk) -notmatch "Paste from Other Computer") (Last-Results $desk)

    # Pairing: the code on Desk, typed on Laptop; a wrong one first.
    Open-Copy $desk "connect another computer" "{ENTER}{ENTER}"
    Start-Sleep -Milliseconds 500
    Save-LamhixWindow "$Out\devices-code.png"
    $code = if ((Read-Log $desk) -match "code (\d{6}) at") { $Matches[1] }
    $wrong = if ($code -eq "111111") { "222222" } else { "111111" }
    Open-Copy $laptop "connect another computer" "{ENTER}{DOWN}{ENTER}"
    Save-LamhixWindow "$Out\devices-type.png"
    Send-LamhixKeys "$wrong 127.0.0.1{ENTER}"
    Result "wrong code" (Wait-Log $laptop "not paired: ") $(if ((Read-Log $laptop) -match "not paired: .*") { $Matches[0].Trim() })
    Save-LamhixWindow "$Out\devices-wrong.png"
    Send-LamhixKeys "^a$code 127.0.0.1{ENTER}"
    $paired = (Wait-Log $laptop "paired with Desk") -and (Wait-Log $desk "paired with Laptop")
    Result "paired" $paired "code of $($code.Length) digits"
    Start-Sleep 1
    Save-LamhixWindow "$Out\devices-paired.png"

    # Text arrives by itself, in its own list; the clipboard of the other isn't touched.
    $Clip::SetText("first from the desk"); $got = Wait-Log $laptop "19 characters from Desk"
    Result "text arrives" $got ""
    $Clip::SetText("second from the desk"); [void](Wait-Log $laptop "20 characters from Desk")
    Open-Copy $laptop "clip " ""
    Result "opens on this computer" ((Last-Results $laptop) -notmatch "from the desk") (Last-Results $laptop)
    Save-LamhixWindow "$Out\devices-list-own.png"
    Send-LamhixKeys "{TAB}"
    Result "Tab, the other's list" ((Last-Results $laptop) -match "second from the desk \| first from the desk") (Last-Results $laptop)
    Save-LamhixWindow "$Out\devices-list-other.png"
    # Pin the older one (actions from the end: Delete, Pin).
    Send-LamhixKeys "{DOWN}^k{UP}{UP}{ENTER}"; Start-Sleep -Milliseconds 400
    Open-Copy $laptop "clip " "{TAB}"
    Result "pin there" ((Last-Results $laptop) -match ": first from the desk \| second") (Last-Results $laptop)

    # What must stay: secrets, files, apps that are left out, a password Lamhix makes.
    $from = (Read-Log $laptop).Length
    Copy-Secret "a secret password"; Start-Sleep 1
    $files = New-Object System.Collections.Specialized.StringCollection; [void]$files.Add("$Root\README.md")
    $Clip::SetFileDropList($files); Start-Sleep 1
    Open-Copy $desk "password" "{ENTER}"; Start-Sleep 1
    $made = $Clip::GetText()
    [IO.File]::WriteAllText($desk.Settings, "share_not_from = `"Other app, powershell`"`n$base")
    Open-Copy $desk "" ""   # reads the settings again
    $Clip::SetText("from an app that is left out"); Start-Sleep 1
    [IO.File]::WriteAllText($desk.Settings, $base); Open-Copy $desk "" ""
    $leftOut = (Read-Log $desk) -match "an app that is left out stays here"
    Result "stays here" ((Read-Log $laptop).Substring($from) -notmatch "characters from Desk" -and $leftOut) "secret, file, made password ($($made.Length) characters), app left out"

    # Paste what Desk copied last into another app, by the command; this clipboard stays.
    $form = New-Object System.Windows.Forms.Form -Property @{ Text = "Paste here"; TopMost = $true; Size = "400,160"; StartPosition = "CenterScreen" }
    $box = New-Object System.Windows.Forms.TextBox -Property @{ Dock = "Fill"; Multiline = $true }
    $form.Controls.Add($box); $form.Show(); $form.Activate(); [void]$box.Focus()
    Copy-Secret "copied on this one"; [System.Windows.Forms.Application]::DoEvents()
    Open-Copy $laptop "paste from other" "{ENTER}"
    for ($i = 0; $i -lt 20; $i++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
    Result "paste command" ($box.Text -eq "second from the desk") $box.Text
    Result "clipboard stays" ($Clip::GetText() -eq "copied on this one") $Clip::GetText()
    # And by Enter on a row of the other's list.
    $box.Clear(); $form.Activate(); [void]$box.Focus(); [System.Windows.Forms.Application]::DoEvents()
    Open-Copy $laptop "clip " "{TAB}{ENTER}"
    for ($i = 0; $i -lt 20; $i++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
    Result "paste a row" ($box.Text -eq "first from the desk") $box.Text
    $form.Close()

    # Copied while the other was off: it gets it when it is back.
    Stop-Copy $laptop
    $Clip::SetText("while it was away"); Start-Sleep 1
    Start-Copy $laptop
    $late = Wait-Log $laptop "17 characters from Desk" 0 30
    Start-Sleep -Milliseconds 500
    Result "delivered later" ($late -and (Received) -match "while it was away" -and (Received) -match "first from the desk") ""

    # Paused with the command.
    $from = (Read-Log $laptop).Length
    Open-Copy $desk "pause or resume sharing" "{ENTER}"; Start-Sleep 1
    $Clip::SetText("while paused"); Start-Sleep 1
    Result "paused" ((Read-Log $laptop).Substring($from) -notmatch "characters from Desk" -and [IO.File]::ReadAllText($desk.Settings) -match "share_copies = false") ""

    # Removing Desk on Laptop (it asks twice) ends it on both, with the copies.
    Open-Copy $laptop "connect another computer" "{ENTER}"
    Save-LamhixWindow "$Out\devices-settings.png"
    Send-LamhixKeys "{DELETE}"; Save-LamhixWindow "$Out\devices-remove.png"; Send-LamhixKeys "{DELETE}"
    Start-Sleep 2
    $left = @($desk, $laptop | ForEach-Object { Get-ChildItem $_.Data -Filter "clipboard-*.json" }).Count
    Open-Copy $desk "paste from other" ""
    Result "removed on both" ($left -eq 0 -and (Received) -eq "" -and (Last-Results $desk) -notmatch "Paste from Other Computer") "$left lists left; $(Last-Results $desk)"
}
finally {
    foreach ($one in $desk, $laptop) { Stop-Copy $one }
    Remove-Item $secondExe -ErrorAction SilentlyContinue
    if ($copiedBefore) { $Clip::SetText($copiedBefore) }
}
if ($script:fails) { exit 1 }
