param([string]$Exe = "", [string]$Out = "")
. "$PSScriptRoot\common.ps1"
if (-not (Find-Python)) { Skip "starting again" "Python isn't installed"; exit 0 }
Start-Part "restart"
Start-MadeUpAI; Set-Setting 'ai = "ollama"'
$before = Get-Answers
Open-Lamhix "ai name three planets" "{ENTER}"; Wait-Answer ($before + 1)
Hide-Lamhix; Stop-Lamhix

$old = "$Root\target\extensions\notes"
if (Test-Path $old) { Remove-Item -Recurse -Force $old }
New-Item -ItemType Directory $old | Out-Null
$notes = ([IO.File]::ReadAllText("$Root\crates\lamhix-core\src\store.json") | ConvertFrom-Json).extensions | Where-Object id -eq "notes"
[IO.File]::WriteAllText("$old\extension.toml", ($notes.files."extension.toml" -replace "(?m)^version = \d+", "version = 1"), $utf8)
[IO.File]::WriteAllText("$old\main.js", 'export const search = () => [{ title: "The old one" }];', $utf8)
[IO.File]::WriteAllText("$old\.from-store", "extension.toml`nmain.js", $utf8)

Start-Lamhix
Open-Lamhix "ai" "{ENTER}"; Start-Sleep -Milliseconds 700; Save-LamhixWindow "$Out\restart-chat.png"
Result "a chat" ((Test-Log "conversation opened") -and [IO.File]::ReadAllText("$data\chats.json").Contains("name three planets")) "it is there after a restart"
Result "extension update" ((Test-Log "extension notes is up to date again") -and -not [IO.File]::ReadAllText("$old\main.js").Contains("The old one")) "an old Notes was replaced by the store's"
Stop-MadeUpAI
Stop-Part
