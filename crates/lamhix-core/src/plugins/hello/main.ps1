# Lamhix sends one JSON request per line on stdin; answer with one JSON line on stdout.
$utf8 = New-Object System.Text.UTF8Encoding $false
$in = New-Object System.IO.StreamReader([Console]::OpenStandardInput(), $utf8)
$out = New-Object System.IO.StreamWriter([Console]::OpenStandardOutput(), $utf8)
$out.AutoFlush = $true

function Get-Items([string]$Name, [bool]$Loud) {
    if (-not $Name) { $Name = 'there' }
    $greeting = "Hello, $Name!"
    if ($Loud) { $greeting = $greeting.ToUpper() }
    @(
        @{ title = $greeting; subtitle = 'Enter copies it'; action = @{ type = 'copy'; text = $greeting } },
        @{ title = 'Say it louder'; icon = '📣'; action = @{ type = 'run'; id = 'louder' } },
        @{ title = 'Search the web for it'; icon = '🔎'
           action = @{ type = 'open'; target = 'https://duckduckgo.com/?q=' + [uri]::EscapeDataString($Name) } }
    )
}

while ($null -ne ($line = $in.ReadLine())) {
    $request = $line | ConvertFrom-Json
    if ($request.type -eq 'search') {
        $reply = @{ type = 'items'; id = $request.id; items = Get-Items $request.query $false }
    } elseif ($request.action -eq 'louder') {
        $reply = @{ type = 'items'; id = $request.id; items = Get-Items $request.query $true }
    } else {
        $reply = @{ type = 'close'; id = $request.id }
    }
    $out.WriteLine(($reply | ConvertTo-Json -Depth 5 -Compress))
}
