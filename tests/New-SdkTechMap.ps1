param(
    [string]$Source = "runtime/reference-map.dat",
    [string]$Out = "runtime/sdk-tech-map.dat"
)

$ErrorActionPreference = "Stop"
dotnet run --project dotnet/Arena -c Release --no-build -- duel-map --source $Source --p1 71,98 --p2 95,105 --out $Out
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# Local test fixture only: shorten production and expose a buildable stretch
# of water without changing the normal rules or the installed game's map.
# The same output is the VERA fixture (live-tech.json); generate another
# copy with -Out runtime/sdk-transport-coast.dat for live-transport-modes.json.
$rules = @"

[General]
BuildSpeed=0.06

[GACNST]
Sight=20

[GAYARD]
Adjacent=16
PlaceAnywhere=yes
"@
$path = (Resolve-Path -LiteralPath $Out).Path
[IO.File]::AppendAllText($path, "`r`n" + $rules + "`r`n", [Text.Encoding]::Latin1)
