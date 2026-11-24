param(
    [string]$Source = "runtime/reference-map.dat",
    [string]$Out = "runtime/sdk-special-test.dat"
)

$ErrorActionPreference = "Stop"
dotnet run --project dotnet/Arena -c Release --no-build -- duel-map --source $Source --p1 71,98 --p2 82,106 --out $Out
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$path = (Resolve-Path -LiteralPath $Out).Path
$encoding = [Text.Encoding]::Latin1
$map = [IO.File]::ReadAllText($path, $encoding)
$oil = "1026530=Neutral,CAOILD,256,72,95,0,None,0,0,1,0,0,None,None,None,0,0"
$map = $map.Replace("[Structures]", "[Structures]`r`n$oil")
# Local test settings only: make the opposing barracks and neutral tech
# reachable during a short probe without changing the original game.
$rules = @"

[General]
BuildSpeed=0.05

[GACNST]
Sight=13

[SPY]
Speed=12
Strength=1200
Prerequisite=GAPILE
Cost=100

[GAPOWR]
Cost=100

[GAPILE]
Cost=100

[ENGINEER]
Cost=100

[E1]
Cost=100
"@
[IO.File]::WriteAllText($path, $map + "`r`n" + $rules + "`r`n", $encoding)
