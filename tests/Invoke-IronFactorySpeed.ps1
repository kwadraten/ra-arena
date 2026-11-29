param(
    [Parameter(Mandatory)][string]$Out,
    [int]$MaxFrames = 8000
)
$ErrorActionPreference = 'Stop'
$dir = (New-Item -ItemType Directory -Path $Out).FullName
$map = Join-Path $dir 'factory-speed.dat'
& "$PSScriptRoot/New-IronFactorySpeedMap.ps1" -Out $map

@{
    # Bot keys sort alphabetically into seats: probe first means the probe is
    # P1 on round 1, and this map's waypoint 0 spawn has clear deploy ground.
    bots           = @{ probe = "$PSScriptRoot/bots/iron-factory-speed-probe"; zidle = "$PSScriptRoot/bots/iron-factory-speed-idle" }
    rules          = 'full'
    # unitCount 0 suppresses MCV deploy offers in the native engine (validated
    # native fixtures all start with units); identical starting units for both
    # seats, and the passive opponent never attacks.
    unitCount      = 4
    startingCredits = 50000
    side           = 0
    scenarioSeed   = 498121141
    intervalFrames = 2
    maxFrames      = $MaxFrames
    botMs          = 800
} | ConvertTo-Json | Set-Content "$dir/config.json" -Encoding utf8

dotnet run --project dotnet/Arena -c Release --no-build -- run --engine cncnet --map $map --config "$dir/config.json" --trace-bot probe --round 1 --out "$dir/match"
$exit = $LASTEXITCODE
if ($exit) {
    $result = Get-Content "$dir/match/results.jsonl" -Raw | ConvertFrom-Json
    if ($result.status -ne 'timeout' -or $result.faults) { exit 1 }
}
& python "$PSScriptRoot/check-iron-factory-speed.py" "$dir/match" --json "$dir/factory-speed-report.json"
exit $LASTEXITCODE
