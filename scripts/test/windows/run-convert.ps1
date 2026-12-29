# Turning files into another kind: every kind from a terminal, then in the window with files
# that were copied, files selected in Explorer, several at once, and a size to stay under.
# FFmpeg is fetched for the test copy (about two minutes).
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-convert.ps1
param([string]$Exe = "", [string]$Out = "", [switch]$NoScreen)
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$files = "$Root\target\test-convert"
Remove-Item -Recurse -Force $files -ErrorAction SilentlyContinue
New-Item -ItemType Directory $files | Out-Null
$log = "$Out\lamhix-convert.log"
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-24} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
# From a terminal: its words, and its exit code in $script:code. What it logs isn't shown.
function Convert-Files([string[]]$Words) {
    $ErrorActionPreference = "Continue"
    $env:RUST_LOG = "off"
    $told = & $Exe convert @Words 2>&1 | ForEach-Object { "$_" }
    $script:code = $LASTEXITCODE
    $told -join " "
}
# Whether a file begins (or, from $At on, goes on) with these letters.
function Test-Start([string]$File, [string]$Letters, [int]$At = 0) {
    if (-not (Test-Path $File)) { return $false }
    $bytes = [IO.File]::ReadAllBytes($File)
    if ($bytes.Length -lt $At + $Letters.Length) { return $false }
    [Text.Encoding]::GetEncoding(28591).GetString($bytes, $At, $Letters.Length) -eq $Letters
}
function Wait-File([string]$File, [int]$Seconds = 20) {
    for ($i = 0; $i -lt $Seconds * 5 -and -not (Test-Path $File); $i++) { Start-Sleep -Milliseconds 200 }
    Test-Path $File
}

# A tone, a photo with noise in it, a table, subtitles and a letter.
$sound = New-Object IO.MemoryStream
$write = New-Object IO.BinaryWriter $sound
$count = 44100 * 6
$write.Write([Text.Encoding]::ASCII.GetBytes("RIFF")); $write.Write([int](36 + $count * 2))
$write.Write([Text.Encoding]::ASCII.GetBytes("WAVEfmt ")); $write.Write(16); $write.Write([int16]1); $write.Write([int16]1)
$write.Write(44100); $write.Write(88200); $write.Write([int16]2); $write.Write([int16]16)
$write.Write([Text.Encoding]::ASCII.GetBytes("data")); $write.Write([int]($count * 2))
$wave = New-Object byte[] ($count * 2)
for ($i = 0; $i -lt $count; $i++) { $wave[2 * $i + 1] = [byte](([int](30 * [math]::Sin($i * 0.06))) -band 255) }
$write.Write($wave)
[IO.File]::WriteAllBytes("$files\tone.wav", $sound.ToArray())
$photo = New-Object System.Drawing.Bitmap 2400, 1600
$draw = [System.Drawing.Graphics]::FromImage($photo)
$area = New-Object System.Drawing.Rectangle 0, 0, 2400, 1600
$draw.FillRectangle((New-Object System.Drawing.Drawing2D.LinearGradientBrush $area, "SteelBlue", "Moccasin", 60), $area)
$random = New-Object Random 7
foreach ($i in 1..700) {
    $brush = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(60, $random.Next(256), $random.Next(256), $random.Next(256)))
    $draw.FillEllipse($brush, $random.Next(2400), $random.Next(1600), $random.Next(300), $random.Next(300))
}
$photo.Save("$files\photo.png")
$photo.Dispose()
[IO.File]::WriteAllText("$files\people.csv", "name,age`nSara,31`nOmar,28`n")
[IO.File]::WriteAllText("$files\talk.srt", "1`n00:00:01,000 --> 00:00:02,500`nHello <i>there</i>`n")
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::Open("$files\letter.docx", "Create")
$entry = New-Object IO.StreamWriter ($zip.CreateEntry("word/document.xml").Open())
$entry.Write('<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Dear Sara,</w:t></w:r></w:p></w:body></w:document>')
$entry.Dispose(); $zip.Dispose()

# What takes FFmpeg says so, and gets it only when it is told to.
$own = "$env:APPDATA\lamhix-test\ffmpeg"
Remove-Item -Recurse -Force $own -ErrorAction SilentlyContinue
if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
    $told = Convert-Files "$files\tone.wav", "to", "mp3"
    Result "it needs FFmpeg" ($code -eq 1 -and $told -match "--download") $told
}
$told = Convert-Files "--download", "$files\tone.wav", "to", "mp3"
Result "sound" ($code -eq 0 -and (Get-Item "$files\tone.mp3").Length -lt 200000) $told
$ffmpeg = "$own\ffmpeg.exe"
if (-not (Test-Path $ffmpeg)) { $ffmpeg = "ffmpeg" }
& $ffmpeg -loglevel error -nostdin -y -f lavfi -i "testsrc2=s=1920x1080:r=30:d=25" -f lavfi -i "sine=440:d=25" -c:v libx264 -preset ultrafast -b:v 9M -c:a aac "$files\film.mov"
& $ffmpeg -loglevel error -nostdin -y -f lavfi -i "testsrc2=s=640x360:r=25:d=2" -c:v libx264 "$files\short.mov"

# Each: a file, what is asked, the copy, and how that begins.
foreach ($case in @(
    @("photo.png", "to jpg", "photo.jpg", ([char]0xFF + [char]0xD8), 0),
    @("photo.png", "to webp", "photo.webp", "WEBP", 8),
    @("photo.png", "to avif", "photo.avif", "ftypavif", 4),
    @("photo.png", "to pdf", "photo.pdf", "%PDF", 0),
    @("photo.png", "to ico", "photo.ico", ([string][char]0 + [char]0 + [char]1), 0),
    @("photo.png", "smaller", "photo smaller.png", "PNG", 1),
    @("photo.png", "to bmp", "photo.bmp", "BM", 0),
    @("tone.wav", "to flac", "tone.flac", "fLaC", 0),
    @("tone.wav", "to ogg", "tone.ogg", "OggS", 0),
    @("short.mov", "to mp4", "short.mp4", "ftyp", 4),
    @("short.mov", "to webm", "short.webm", ([char]0x1A + [char]0x45), 0),
    @("short.mov", "to gif", "short.gif", "GIF89a", 0),
    @("people.csv", "to json", "people.json", "[", 0),
    @("talk.srt", "to vtt", "talk.vtt", "WEBVTT", 0),
    @("letter.docx", "to text", "letter.txt", "Dear Sara,", 0),
    @("letter.docx", "to pdf", "letter.pdf", "%PDF", 0),
    @("photo.pdf", "to png", "photo 2.png", "PNG", 1)
)) {
    $told = Convert-Files (@("$files\$($case[0])") + $case[1].Split(" "))
    Result "$($case[0]) $($case[1])" ($code -eq 0 -and (Test-Start "$files\$($case[2])" $case[3] $case[4])) ($told -replace [regex]::Escape("$files\"), "")
}
$before = (Get-FileHash "$files\photo.png").Hash
$told = Convert-Files "$files\photo.jpg", "to", "jpg", "under", "100", "kb"
Result "under a size" ((Get-Item "$files\photo smaller.jpg").Length -le 100000) ($told -replace [regex]::Escape("$files\"), "")
$told = Convert-Files "$files\short.mov", "to", "mp3"
Result "no sound in it" ($code -eq 1 -and $told -match "no sound") ($told -replace [regex]::Escape("$files\"), "")
$told = Convert-Files "$files\photo.pdf", "$files\photo.pdf", "merge"
Result "one PDF of two" ($code -eq 0 -and $told -match "\.pdf \(") ($told -replace [regex]::Escape("$files\"), "")
$told = Convert-Files "$files\photo merged.pdf", "to", "jpg"
$pages = (Get-ChildItem "$files\photo merged" -ErrorAction SilentlyContinue).Name -join ", "
Result "a picture of each page" ($code -eq 0 -and $pages -eq "Page 1.jpg, Page 2.jpg") $pages
Copy-Item "$files\letter.pdf" "$files\again.pdf"
$told = Convert-Files "$files\again.pdf", "to", "text"
Result "the letter is in it" ($code -eq 0 -and (Get-Content -Raw "$files\again.txt") -match "Dear Sara") ""
Result "the original stays" ((Get-FileHash "$files\photo.png").Hash -eq $before) ""
if ($NoScreen) { if ($script:fails) { exit 1 }; "All passed"; exit 0 }

# In the window. What was on the clipboard is put back at the end.
$clip = [System.Windows.Forms.Clipboard]::GetText()
Get-ChildItem $files -Exclude photo.png, film.mov, short.mov, tone.wav | Remove-Item -Recurse
Start-Lamhix $Exe $log
try {
Set-Clipboard -Path "$files\photo.png"
Send-Lamhix $Exe "to jpg" ""
Save-LamhixWindow "$Out\convert-row.png"
Send-LamhixKeys "{ENTER}"
Result "copied, to jpg" (Wait-File "$files\photo.jpg") ""
Start-Sleep -Milliseconds 700
Save-LamhixWindow "$Out\convert-done.png"
Send-LamhixKeys "webp under 200 kb"
Save-LamhixWindow "$Out\convert-choose.png"
Send-LamhixKeys "{ENTER}"
Result "typed in the window" ((Wait-File "$files\photo.webp") -and (Get-Item "$files\photo.webp").Length -le 200000) "webp under 200 kb"
# The arrow at the top goes back to the search, which stays open.
Use-LamhixMouse 26 31; Send-LamhixKeys "6*7"; Save-LamhixWindow "$Out\convert-arrow.png"
Result "the arrow back" (((Get-Content $log -Encoding UTF8) -join "`n") -match '(?s)back with the arrow.*results for "6\*7": 42') "to the search"
Send-LamhixKeys "{ESC}{ESC}"

# Those selected in Explorer, and the clipboard as it was.
[System.Windows.Forms.Clipboard]::SetText("kept")
$window = (New-Object -ComObject Shell.Application)
Start-Process explorer "/select,`"$files\short.mov`""
$there = $null
for ($i = 0; $i -lt 40 -and -not $there; $i++) {
    Start-Sleep -Milliseconds 250
    $there = $window.Windows() | Where-Object { $_.Document.Folder.Self.Path -eq $files } | Select-Object -First 1
}
Start-Sleep 1
[LamhixTestWin]::SetForegroundWindow([IntPtr]$there.HWND) | Out-Null; Start-Sleep -Milliseconds 500
Send-Lamhix $Exe "to gif" "{ENTER}"
Result "selected in Explorer" (Wait-File "$files\short.gif") ""
Result "the clipboard stays" ([System.Windows.Forms.Clipboard]::GetText() -eq "kept") ""
Start-Sleep -Milliseconds 700
Save-LamhixWindow "$Out\convert-video.png"
Send-LamhixKeys "{ESC}{ESC}"
$there.Quit()

# Several at once, and a long one that is left alone and then stopped.
Set-Clipboard -Path "$files\film.mov", "$files\short.mov"
Send-Lamhix $Exe "convert files" "{ENTER}"
Start-Sleep -Milliseconds 700
Save-LamhixWindow "$Out\convert-several.png"
Send-LamhixKeys "webm"
Send-LamhixKeys "{ENTER}"; Start-Sleep 2
Save-LamhixWindow "$Out\convert-working.png"
Send-LamhixKeys "{ESC}"; Start-Sleep -Milliseconds 400
Save-LamhixWindow "$Out\convert-goes-on.png"
Result "it goes on" ([bool](Get-Process ffmpeg -ErrorAction SilentlyContinue)) "while something else is searched"
Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
Save-LamhixWindow "$Out\convert-back.png"
Send-LamhixKeys "{ENTER}"; Start-Sleep 1
$left = Get-ChildItem $files | Where-Object { $_.Name -match "webm|lamhix" }
Result "stopped" (-not (Get-Process ffmpeg -ErrorAction SilentlyContinue) -and -not ($left | Where-Object { $_.Name -match "film" })) "nothing half done is left"
Send-LamhixKeys "{ESC}{ESC}"
}
finally {
    if ($clip) { [System.Windows.Forms.Clipboard]::SetText($clip) } else { [System.Windows.Forms.Clipboard]::Clear() }
    Get-TestLamhix | Stop-Process -Force
}
if ($script:fails) { "$($script:fails) failed"; exit 1 }
"All passed"
