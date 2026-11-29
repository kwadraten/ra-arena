# Pack the multi-file iron bot and run one headless match, then print the
# result row essentials. Serializes pack-then-run so the match snapshot
# always uses the fresh bundle.
#
# Usage: pwsh tools/iter-iron.ps1 [-Config examples/iron-quick.json] [-Out runs/iron-quick-qN] [-Round 1]
param(
    [string]$Config = "examples/iron-quick.json",
    [string]$Out = "runs/iron-quick-auto",
    [int]$Round = 1,
    [string]$Engine = ""
)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)

python tools/pack-bot.py bots/iron --out bots/iron-packed.lua
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$engineArgs = @()
if ($Engine -ne "") { $engineArgs = @("--engine", $Engine) }

dotnet run --project dotnet/Arena -c Release --no-build -- `
    run --mode headless --config $Config --round $Round @engineArgs --out $Out | Select-Object -Last 4

$results = Join-Path $Out "results.jsonl"
if (Test-Path $results) {
    $line = Get-Content $results -TotalCount 1
    $r = $line | ConvertFrom-Json
    Write-Output "=== key metrics"
    Write-Output ("status: {0}  winner: {1}" -f $r.status, $r.winner)
    Write-Output ("ordersByKind: " + ($r.ordersByKind | ConvertTo-Json -Compress))
    Write-Output ("seenBuildings p1: " + ($r.seenBuildingTypes[0] -join ","))
    Write-Output ("seenBuildings p2: " + ($r.seenBuildingTypes[1] -join ","))
    Write-Output ("seenUnits p1: " + ($r.seenUnitTypes[0] -join ","))
    Write-Output ("seenUnits p2: " + ($r.seenUnitTypes[1] -join ","))
}
