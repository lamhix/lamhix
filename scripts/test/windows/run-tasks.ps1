# Scheduled tasks: a reminder, a script and a question that come in a few seconds, pausing,
# changing, deleting and undoing, and what was missed while Lamhix was closed. The AI that works
# them out and answers the question is made up (scripts\test\ai.py), so it needs Python. Two or
# three notifications show up. About two minutes.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-tasks.ps1
param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\capture.ps1"
if (-not $Exe) { $Exe = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\release\lamhix.exe" } else { "$Root\target\release\lamhix.exe" } }
if (-not $Out) { $Out = "$Root\target\test-shots" }
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$Out\lamhix-tasks.log"
$data = "$env:APPDATA\lamhix-test"
$kept = "$data\tasks.json"
Remove-Item $kept, "$data\chats.json" -ErrorAction SilentlyContinue
$script:fails = 0
function Result([string]$Name, [bool]$Ok, [string]$Detail) {
    if (-not $Ok) { $script:fails++ }
    "{0,-4} {1,-22} {2}" -f ($(if ($Ok) { "OK" } else { "FAIL" })), $Name, $Detail
}
function Read-Log { @(Get-Content $log -Encoding UTF8 -ErrorAction SilentlyContinue) }
function Get-Rows([string]$Query) {
    $line = Read-Log | Where-Object { $_.Contains("results for `"$Query`": ") } | Select-Object -Last 1
    "$line" -replace '^.*?": ', ''
}
function Read-Kept { if (Test-Path $kept) { Get-Content $kept -Raw -Encoding UTF8 } else { "" } }
# Wait until the log says it.
function Result-Said([string]$Name, [string]$What, [int]$Seconds) {
    for ($i = 0; $i -lt $Seconds * 5; $i++) {
        $line = Read-Log | Where-Object { $_.Contains($What) } | Select-Object -Last 1
        if ($line) { break }
        Start-Sleep -Milliseconds 200
    }
    Result $Name ([bool]$line) ("$line" -replace '^\[[^\]]*\] ', '')
}
function Use-Ollama {
    $rest = Get-Content $script:TestSettings -Encoding UTF8
    [IO.File]::WriteAllLines($script:TestSettings, @('ai = "ollama"') + $rest)
}
# Type it, have the AI work it out, and take what it made of it.
function Add-Task([string]$Query) {
    Send-Lamhix $Exe $Query "{ENTER}"; Start-Sleep -Milliseconds 1500
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
}
$env:OLLAMA_HOST = "127.0.0.1:18767"
$server = Start-Process python -ArgumentList "`"$Root\scripts\test\ai.py`" serve 18767 `"$Out\tasks-asked.jsonl`"" -WindowStyle Hidden -PassThru
try {
    Start-Lamhix $Exe $log
    $started = Get-Date
    $query = "schedule greet Sam"
    Send-Lamhix $Exe $query ""; Start-Sleep -Milliseconds 400
    Result "without an AI" (-not (Get-Rows $query).Contains("Schedule: ")) (Get-Rows $query)
    & $Exe hide
    Use-Ollama; Start-Sleep 1
    Send-Lamhix $Exe "schedule " ""; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\tasks-none.png"
    Result "examples" ((Get-Rows "schedule ").StartsWith("Every weekday at 9 open")) ""
    & $Exe hide
    Send-Lamhix $Exe $query ""; Start-Sleep -Milliseconds 400
    Result "with an AI" ((Get-Rows $query).StartsWith("Schedule: greet Sam")) (Get-Rows $query)
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500; Save-LamhixWindow "$Out\tasks-unclear.png"
    Result "without a time" ((Get-Rows $query).StartsWith("When should that be?")) (Get-Rows $query)
    & $Exe hide
    $query = "every day at 9:00 greet Sam"
    Send-Lamhix $Exe $query ""; Start-Sleep -Milliseconds 400
    Result "only after schedule" (-not (Get-Rows $query).Contains("Schedule")) (Get-Rows $query)
    & $Exe hide
    $query = "schedule evry day at 9:00 greet Sam"
    Send-Lamhix $Exe $query ""; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\tasks-typed.png"
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500; Save-LamhixWindow "$Out\tasks-new.png"
    Result "what to do" ((Get-Rows $query).StartsWith("Test Greeting")) (Get-Rows $query)
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 700; Save-LamhixWindow "$Out\tasks-list.png"
    Result "schedule it" ((Read-Kept).Contains('"argument": "Sam"') -and (Get-Rows "schedule ").StartsWith("Test Greeting")) (Get-Rows "schedule ")
    & $Exe hide

    # The first come only 20 seconds after the start.
    foreach ($query in "schedule in 2s greet Lina", "schedule remind me in 3s to drink water", "schedule in 4s ask why is the sky blue") {
        Add-Task $query; & $Exe hide
    }
    Result-Said "a script" "scheduled task: Test Greeting" 30
    $passed = [int]((Get-Date) - $started).TotalSeconds
    Result "not at the start" ($passed -ge 13) "it lets the computer start first: $passed seconds"
    Result-Said "a reminder" "scheduled task: drink water" 10
    Result-Said "a question" "the AI answered: " 10
    Start-Sleep 1
    Result "all went well" (@(Read-Log | Where-Object { $_.Contains("finished: Well") }).Count -eq 3) ""
    Send-Lamhix $Exe "schedule sky" "{DOWN}^k{DOWN}{ENTER}"; Start-Sleep -Milliseconds 700; Save-LamhixWindow "$Out\tasks-answers.png"
    Result-Said "its answers" "conversation opened" 2
    & $Exe hide

    # Under the row for a new one.
    Send-Lamhix $Exe "schedule sam" "{DOWN}^k{DOWN}{ENTER}"; Start-Sleep -Milliseconds 500
    Result "pause" ((Read-Kept).Contains('"paused": true')) ""
    Send-LamhixKeys "^k{DOWN}{ENTER}"; Start-Sleep -Milliseconds 500
    Result "go on" (-not (Read-Kept).Contains('"paused": true')) ""
    # Delete is the last of the actions, and Change… is above it.
    Send-LamhixKeys "^k{UP}{ENTER}"; Start-Sleep -Milliseconds 500
    Result "delete" (-not (Read-Kept).Contains('"argument": "Sam"')) ""
    Send-LamhixKeys "^z"; Start-Sleep -Milliseconds 500
    Result "undo it" ((Read-Kept).Contains('"argument": "Sam"')) ""
    $before = [regex]::Matches((Read-Kept), '"title"').Count
    & $Exe hide
    Send-Lamhix $Exe "schedule sam" "{DOWN}^k{UP}{UP}{ENTER}"; Start-Sleep -Milliseconds 500; Save-LamhixWindow "$Out\tasks-change.png"
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 1500
    Send-LamhixKeys "{ENTER}"; Start-Sleep -Milliseconds 500
    Result "change" ([regex]::Matches((Read-Kept), '"title"').Count -eq $before) "it takes the place of the old one"
    & $Exe hide

    # What came while Lamhix was closed: a script is made up for, the volume is not.
    Add-Task "schedule every day at 23:59 open volume up"; & $Exe hide
    Get-TestLamhix | Stop-Process -Force
    Start-Sleep 1
    $hour = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() - 3600
    [IO.File]::WriteAllText($kept, ((Read-Kept) -replace '"next": \d+', "`"next`": $hour"))
    Start-Lamhix $Exe $log
    Use-Ollama
    Result-Said "afterwards" "scheduled task: Test Greeting" 30
    Result-Said "not everything" "missed: Volume Up" 5
    Start-Sleep 1.5
    Send-Lamhix $Exe "schedule " ""; Start-Sleep -Milliseconds 400; Save-LamhixWindow "$Out\tasks-missed.png"
    $times = @(Read-Log | Where-Object { $_.Contains("scheduled task: ") }).Count
    Result "once" ($times -eq 1) "$times"
    & $Exe hide
}
finally {
    Get-TestLamhix | Stop-Process -Force
    Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
    Remove-Item $kept, "$data\chats.json" -ErrorAction SilentlyContinue
}
if ($script:fails) { "$($script:fails) failed"; exit 1 }
"All passed"
