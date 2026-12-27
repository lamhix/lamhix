# Copying between computers, with two copies of Lamhix on this one ("Desk" and "Laptop"),
# which talk over 127.0.0.1 only. Pairs them by code, copies text, images and files, looks at
# the two lists, pastes, and checks what must not be sent. Laptop neither records nor sends,
# as both copies see the same clipboard. Takes about two minutes.
# It types and pastes into the window in front: leave the computer alone while it runs.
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
$laptop = @{ Exe = $secondExe; Name = "Laptop"; Instance = "test2"; Keys = "^%+{F10}"; Settings = "$Root\target\laptop\settings.toml"; Log = "$Out\lamhix-laptop.log" }
Remove-Item "$Root\target\laptop", "$Root\target\backups" -Recurse -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$Root\target\laptop", "$Root\target\scripts" | Out-Null
foreach ($one in $desk, $laptop) {
    $one.Data = "$env:APPDATA\lamhix-$($one.Instance)"
    Remove-Item "$($one.Data)\devices.json", "$($one.Data)\sync.json", "$($one.Data)\clipboard*.json", "$($one.Data)\shared-files.json", "$($one.Data)\received", "$($one.Data)\clipboard" -Recurse -ErrorAction SilentlyContinue
}
$base = [IO.File]::ReadAllText("$Root\scripts\test\settings.toml")
[IO.File]::WriteAllText($desk.Settings, $base)
[IO.File]::WriteAllText($laptop.Settings, (($base -replace "F11", "F10" -replace "clipboard_history = true", "clipboard_history = false`nshare_copies = false")))
$env:LAMHIX_BIND = "127.0.0.1"
$work = "$Root\target\devices-test"
Remove-Item $work -Recurse -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$work\project\inner\empty" | Out-Null
# A computer that goes away in the middle: its copy of Lamhix is halted for a while.
Add-Type -Namespace Lamhix -Name Halt -MemberDefinition @'
[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr process);
[DllImport("ntdll.dll")] public static extern int NtResumeProcess(IntPtr process);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int length);
'@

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
# Copy something, again if the clipboard is in use: both copies look at it all the time.
function Copy-This($What) { $Clip::SetDataObject($What, $true, 20, 50) }
function Copy-Files([string[]]$Paths) {
    $list = New-Object System.Collections.Specialized.StringCollection; $list.AddRange($Paths)
    $data = New-Object System.Windows.Forms.DataObject; $data.SetFileDropList($list); Copy-This $data
}
# Put text on the clipboard as a password manager does.
function Copy-Secret([string]$Text) {
    $data = New-Object System.Windows.Forms.DataObject
    $data.SetText($Text)
    $data.SetData("ExcludeClipboardContentFromMonitorProcessing", (New-Object IO.MemoryStream (,[byte[]](1, 0, 0, 0))))
    Copy-This $data
}
# What is in front, for when a paste went elsewhere.
function In-Front { $text = New-Object Text.StringBuilder 100; [void][Lamhix.Halt]::GetWindowText([Lamhix.Halt]::GetForegroundWindow(), $text, 100); "in front: $text" }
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
    Copy-This "first from the desk"; $got = Wait-Log $laptop "19 characters from Desk"
    Result "text arrives" $got ""
    Copy-This "second from the desk"; [void](Wait-Log $laptop "20 characters from Desk")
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

    # What must stay: secrets, apps that are left out, a password Lamhix makes.
    $from = (Read-Log $laptop).Length
    Copy-Secret "a secret password"; Start-Sleep 1
    Open-Copy $desk "password" "{ENTER}"; Start-Sleep 1
    $made = $Clip::GetText()
    [IO.File]::WriteAllText($desk.Settings, "share_not_from = `"Other app, powershell`"`n$base")
    Open-Copy $desk "" ""   # reads the settings again
    Copy-This "from an app that is left out"; Start-Sleep 1
    [IO.File]::WriteAllText($desk.Settings, $base); Open-Copy $desk "" ""
    $leftOut = (Read-Log $desk) -match "an app that is left out stays here"
    Result "stays here" ((Read-Log $laptop).Substring($from) -notmatch "characters from Desk" -and $leftOut) "secret, made password ($($made.Length) characters), app left out"

    # Paste what Desk copied last into another app, by the command; this clipboard stays.
    $form = New-Object System.Windows.Forms.Form -Property @{ Text = "Paste here"; TopMost = $true; Size = "400,160"; StartPosition = "CenterScreen" }
    $box = New-Object System.Windows.Forms.TextBox -Property @{ Dock = "Fill"; Multiline = $true }
    $form.Controls.Add($box); $form.Show(); $form.Activate(); [void]$box.Focus()
    Copy-Secret "copied on this one"; [System.Windows.Forms.Application]::DoEvents()
    Open-Copy $laptop "paste from other" "{ENTER}"
    for ($i = 0; $i -lt 20; $i++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
    Result "paste command" ($box.Text -eq "second from the desk") "$($box.Text); $(In-Front)"
    Result "clipboard stays" ($Clip::GetText() -eq "copied on this one") $Clip::GetText()
    # And by Enter on a row of the other's list.
    $box.Clear(); $form.Activate(); [void]$box.Focus(); [System.Windows.Forms.Application]::DoEvents()
    Open-Copy $laptop "clip " "{TAB}{ENTER}"
    for ($i = 0; $i -lt 20; $i++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
    Result "paste a row" ($box.Text -eq "first from the desk") "$($box.Text); $(In-Front)"

    # Images and files: what the app in front finds on the clipboard when it is told to paste.
    $script:pasted = $null
    $box.Add_KeyDown({
        if ($_.Control -and $_.KeyCode -eq "V") {
            $script:found = try { $Clip::GetDataObject().GetFormats() -join "," } catch { "$_" }
            if ($Clip::ContainsImage()) { $script:pasted = $Clip::GetImage() }
            elseif ($Clip::ContainsFileDropList()) { $script:pasted = @($Clip::GetFileDropList()) }
            # A text box shows neither, so say what came.
            if ($script:pasted) { $box.Text = "Pasted: " + $(if ($script:pasted -is [array]) { $script:pasted -join ", " } else { "an image" }) }
        }
    })
    function Wait-Paste([double]$Seconds = 4) {
        for ($i = 0; $i -lt $Seconds * 10 -and $null -eq $script:pasted; $i++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
        for ($i = 0; $i -lt 20; $i++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
    }
    # For a paste that failed: whether the key press came, and what was on the clipboard then.
    function Why { if ($null -eq $script:found) { "no key press came" } else { "found: $script:found" }; "text box: $($box.Text)"; In-Front }
    function Front { $script:pasted = $script:found = $null; $box.Clear(); $form.Activate(); [void]$box.Focus(); [System.Windows.Forms.Application]::DoEvents() }

    $picture = New-Object System.Drawing.Bitmap 1600, 900
    $draw = [System.Drawing.Graphics]::FromImage($picture); $draw.Clear("OliveDrab"); $draw.FillEllipse([System.Drawing.Brushes]::White, 500, 150, 600, 600); $draw.Dispose()
    $from = (Read-Log $laptop).Length
    Copy-This $picture
    Result "image arrives" (Wait-Log $laptop "an image of 1600 x 900 from Desk" $from) ""
    Copy-Secret "copied on this one"; Front
    Open-Copy $laptop "clip " "{TAB}"
    # The pinned text is first.
    Send-LamhixKeys "{DOWN}"; Start-Sleep -Milliseconds 500; Save-LamhixWindow "$Out\devices-image.png"
    Send-LamhixKeys "{ENTER}"; Wait-Paste
    $same = $script:pasted -is [System.Drawing.Bitmap] -and $script:pasted.Width -eq 1600 -and $script:pasted.GetPixel(5, 5).ToArgb() -eq $picture.GetPixel(5, 5).ToArgb() -and $script:pasted.GetPixel(800, 450).ToArgb() -eq $picture.GetPixel(800, 450).ToArgb()
    Result "image pasted" ($same -and $Clip::GetText() -eq "copied on this one") "$($script:pasted.Width) x $($script:pasted.Height); clipboard: $($Clip::GetText()); $((Why) -join '; ')"

    $bytes = New-Object byte[] 30000000; (New-Object Random 1).NextBytes($bytes)
    [IO.File]::WriteAllBytes("$work\project\inner\big.bin", $bytes)
    1..50 | ForEach-Object { [IO.File]::WriteAllText("$work\project\$_.txt", "file $_") }
    $note = "$work\" + [string][char]0x645 + [char]0x644 + [char]0x641 + ".txt"
    [IO.File]::WriteAllText($note, "a note")
    $from = (Read-Log $laptop).Length
    Copy-Files "$work\project", $note
    $named = Wait-Log $laptop "the names of 2 files from Desk" $from
    Start-Sleep -Milliseconds 500
    Result "files are only named" ($named -and -not (Get-ChildItem "$($laptop.Data)\received" -ErrorAction SilentlyContinue)) ""
    Copy-Secret "copied on this one"; Front
    Open-Copy $laptop "clip " "{TAB}{DOWN}"; Save-LamhixWindow "$Out\devices-files.png"
    Send-LamhixKeys "{ENTER}"; Wait-Paste
    $got = @($script:pasted)
    $whole = $got.Count -eq 2 -and (Get-FileHash "$($got[0])\inner\big.bin").Hash -eq (Get-FileHash "$work\project\inner\big.bin").Hash -and
        (Test-Path "$($got[0])\inner\empty") -and [IO.File]::ReadAllText("$($got[0])\50.txt") -eq "file 50" -and
        [IO.Path]::GetFileName($got[1]) -eq [IO.Path]::GetFileName($note) -and [IO.File]::ReadAllText($got[1]) -eq "a note"
    Result "files pasted" ($whole -and $got[0] -like "$($laptop.Data)*" -and $Clip::GetText() -eq "copied on this one") "$($got.Count) copied; clipboard: $($Clip::GetText()); $((Why) -join '; ')"

    # Again: they are here, so nothing is sent.
    # Desk saw them on the clipboard they share here while Laptop pasted, and sent their names as
    # a copy of its own: that row is first now, and the one from before is under it.
    $from = (Read-Log $laptop).Length; Front
    Open-Copy $laptop "clip " "{TAB}{DOWN 2}{ENTER}"; Wait-Paste
    $again = @($script:pasted)
    Result "files pasted again" ($again.Count -eq 2 -and $again[0] -eq $got[0] -and (Read-Log $laptop).Substring($from) -match "it is here already") "$((Why) -join '; ')"

    # Files that take long: how far they are, Enter stops them, and they end on the clipboard.
    $from = (Read-Log $laptop).Length
    Copy-Files "$work\project\inner\big.bin"; [void](Wait-Log $laptop "the names of 1 files from Desk" $from)
    Copy-Secret "copied on this one"
    # Its handle is good as long as this is around.
    Use-Copy $desk; $process = Get-TestLamhix; $halted = $process.Handle
    foreach ($stop in $true, $false) {
        Front
        Open-Copy $laptop "clip " "{TAB}{DOWN}"
        $from = (Read-Log $laptop).Length
        [void][Lamhix.Halt]::NtSuspendProcess($halted)
        try {
            Send-LamhixKeys "{ENTER}"; Start-Sleep 4
            if ($stop) {
                # Not Open-Copy, which would talk to the halted one.
                [System.Windows.Forms.SendKeys]::SendWait($laptop.Keys); Start-Sleep -Milliseconds 400
                & $laptop.Exe search "clip "; Start-Sleep -Milliseconds 600
                Send-LamhixKeys "{TAB}{DOWN}"; Save-LamhixWindow "$Out\devices-getting.png"
                Send-LamhixKeys "{ENTER}"
                Result "stopped" (Wait-Log $laptop "big.bin: stopped" $from) ""
                Send-LamhixKeys "{ESC}"
            }
        } finally { [void][Lamhix.Halt]::NtResumeProcess($halted) }
        if (-not $stop) {
            $came = Wait-Log $laptop "got big.bin from Desk" $from 10
            Start-Sleep -Milliseconds 500; [System.Windows.Forms.Application]::DoEvents()
            $there = @($Clip::GetFileDropList())
            Result "late, on the clipboard" ($came -and $null -eq $script:pasted -and $there.Count -eq 1 -and (Get-Item $there[0]).Length -eq $bytes.Length) "$($there.Count) file"
        }
    }
    Result "nothing left behind" (@(Get-ChildItem "$($laptop.Data)\received").Count -eq 2) "$(@(Get-ChildItem "$($laptop.Data)\received").Count) folders of files"

    # Gone since: it says so, and pastes nothing.
    $from = (Read-Log $laptop).Length
    Copy-Files "$work\project\1.txt"; [void](Wait-Log $laptop "the names of 1 files from Desk" $from)
    Remove-Item "$work\project\1.txt"; Front
    Open-Copy $laptop "clip " "{TAB}{DOWN}{ENTER}"
    $said = Wait-Log $laptop "could not get 1.txt: .*" $from
    Result "file is gone" ($said -and $null -eq $script:pasted) $(if ((Read-Log $laptop) -match "could not get 1.txt: .*") { $Matches[0].Trim() })
    $form.Close()

    # Copied while the other was off: it gets it when it is back.
    Stop-Copy $laptop
    Copy-Item $laptop.Log "$Out\lamhix-laptop-before.log"
    Copy-This "while it was away"; Start-Sleep 1
    Start-Copy $laptop
    $late = Wait-Log $laptop "17 characters from Desk" 0 30
    Start-Sleep -Milliseconds 500
    Result "delivered later" ($late -and (Received) -match "while it was away" -and (Received) -match "first from the desk") ""

    # Paused with the command.
    $from = (Read-Log $laptop).Length
    Open-Copy $desk "pause or resume sharing" "{ENTER}"; Start-Sleep 1
    Copy-This "while paused"; Start-Sleep 1
    Result "paused" ((Read-Log $laptop).Substring($from) -notmatch "characters from Desk" -and [IO.File]::ReadAllText($desk.Settings) -match "share_copies = false") ""

    # The same snippets and scripts on both, and nothing else: chosen on Desk first, in the file,
    # then on Laptop, in the settings.
    $deskScript = "$Root\target\scripts\desk.ps1"; $laptopScript = "$Root\target\laptop\scripts\desk.ps1"
    [IO.File]::WriteAllText($deskScript, "# @lamhix.title From The Desk`nWrite-Output hello`n")
    [IO.File]::WriteAllText($desk.Settings, "keep_alike = [`"snippets`", `"scripts`"]`n" + [IO.File]::ReadAllText($desk.Settings))
    Open-Copy $desk "cmd" ""; Start-Sleep 1
    $theirs = [IO.File]::ReadAllText($laptop.Settings) -replace '(?m)^sig = .*', "sig = `"From the laptop`"`nmine = `"only on the laptop`""
    [IO.File]::WriteAllText($laptop.Settings, "accent = `"teal`"`n$theirs")
    $from = (Read-Log $laptop).Length
    Open-Copy $laptop "connect another computer" "{ENTER}"
    Send-LamhixKeys "{DOWN 3}{ENTER}{DOWN}{ENTER}{DOWN 5}{ENTER}"; Save-LamhixWindow "$Out\devices-alike.png"
    $came = Wait-Log $laptop "from another computer: .*scripts/desk.ps1" $from; Start-Sleep 1
    $here = [IO.File]::ReadAllText($desk.Settings); $there = [IO.File]::ReadAllText($laptop.Settings)
    Result "the same settings" ($here -match '(?m)^mine = ' -and $here -notmatch 'teal' -and $there -match "Best regards" -and $there -notmatch "From the laptop") "the snippets are, the colour isn't"
    Open-Copy $laptop "from the desk" ""
    Result "the same scripts" ($came -and (Last-Results $laptop) -match "From The Desk") (Last-Results $laptop)
    [IO.File]::WriteAllText($laptop.Settings, ($there -replace '(?m)^mine = .*\r?\n', ""))
    Remove-Item $laptopScript -ErrorAction SilentlyContinue
    Open-Copy $laptop "cmd" ""; Start-Sleep 2
    Result "removed there too" ([IO.File]::ReadAllText($desk.Settings) -notmatch '(?m)^mine = ' -and -not (Test-Path $deskScript) -and (Test-Path "$Root\target\backups\*\scripts\desk.ps1")) "and kept in backups"

    # Removing Desk on Laptop (it asks twice) ends it on both, with the copies.
    Open-Copy $laptop "connect another computer" "{ENTER}"
    Save-LamhixWindow "$Out\devices-settings.png"
    Send-LamhixKeys "{DELETE}"; Save-LamhixWindow "$Out\devices-remove.png"; Send-LamhixKeys "{DELETE}"
    Start-Sleep 2
    $left = @($desk, $laptop | ForEach-Object { Get-ChildItem $_.Data -Filter "clipboard-*.json"; Get-ChildItem "$($_.Data)\clipboard" -Directory -ErrorAction SilentlyContinue; Get-ChildItem $_.Data -Filter "shared-files.json" }).Count
    Open-Copy $desk "paste from other" ""
    Result "removed on both" ($left -eq 0 -and (Received) -eq "" -and (Last-Results $desk) -notmatch "Paste from Other Computer") "$left lists left; $(Last-Results $desk)"
}
finally {
    foreach ($one in $desk, $laptop) { Stop-Copy $one }
    Remove-Item $secondExe -ErrorAction SilentlyContinue
    Remove-Item $work, "$Root\target\laptop", "$Root\target\backups", "$($laptop.Data)\received" -Recurse -ErrorAction SilentlyContinue
    if ($copiedBefore) { $Clip::SetText($copiedBefore) }
}
if ($script:fails) { exit 1 }
