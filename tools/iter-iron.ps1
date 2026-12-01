# Run one headless round with a staged C++ Iron config and print key metrics.
# Usage: pwsh -File tools/iter-iron.ps1 -Config examples/iron-vs-brutal.json -Out runs/iron-quick-auto [-Round 1]
param(
    [Parameter(Mandatory)][string]$Config,
    [Parameter(Mandatory)][string]$Out,
    [ValidateRange(1, [int]::MaxValue)][int]$Round = 1,
    [ValidateSet('vera', 'cncnet')][string]$Engine = 'vera'
)
$ErrorActionPreference = 'Stop'
$configPath = (Resolve-Path -LiteralPath $Config).Path
$outPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
if (Test-Path -LiteralPath $outPath) { throw "Choose a new output directory: $outPath" }
$cfg = Get-Content -LiteralPath $configPath -Raw | ConvertFrom-Json -AsHashtable
if ($cfg.trustedBots -or $cfg.bots.iron.kind -cne 'cpp') { throw 'Use a config with staged kind: cpp Iron, without trustedBots.' }
foreach ($bot in $cfg.bots.Values) {
    if ($bot.kind -cne 'cpp') { throw 'All configured bots must use kind: cpp.' }
}

Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    dotnet run --project dotnet/Arena -c Release --no-build -- `
        run --engine $Engine --mode headless --config $configPath --round $Round --out $outPath
    $code = $LASTEXITCODE
} finally {
    Pop-Location
}

$results = Join-Path $outPath 'results.jsonl'
if (Test-Path -LiteralPath $results -PathType Leaf) {
    $r = Get-Content -LiteralPath $results -TotalCount 1 | ConvertFrom-Json
    Write-Output '=== key metrics'
    Write-Output ('status: {0}  winner: {1}' -f $r.status, $r.winner)
    Write-Output ('botWorkers: ' + ($r.botWorkers -join ','))
    Write-Output ('ordersByKind: ' + ($r.ordersByKind | ConvertTo-Json -Compress))
    Write-Output ('seenBuildings: ' + ($r.seenBuildingTypes | ConvertTo-Json -Compress -Depth 4))
    Write-Output ('seenUnits: ' + ($r.seenUnitTypes | ConvertTo-Json -Compress -Depth 4))
}
exit $code
