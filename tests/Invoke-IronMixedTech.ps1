param([Parameter(Mandatory)][string]$Out,[string]$Bot='bots/iron-packed.lua',[switch]$Autonomous,[int]$MaxFrames=5500)
$ErrorActionPreference='Stop'
$dir=(New-Item -ItemType Directory -Path $Out).FullName
$map=Join-Path $dir 'mixed.dat'
& "$PSScriptRoot/New-IronMixedTechMap.ps1" -Out $map
$packed=(Resolve-Path $Bot).Path
if ($Autonomous) {
    Copy-Item -LiteralPath $packed -Destination "$dir/probe.lua"
} else {
    $wrapper=[IO.File]::ReadAllText("$PSScriptRoot/iron-mixed-tech-setup.lua")+"`nlocal iron=(function()`n"+[IO.File]::ReadAllText($packed)+"`nend)()`nlocal ready=false`nreturn function(api) if not ready then local busy,a=setup(api); if busy then return a end; ready=true end; return iron(api) end`n"
    [IO.File]::WriteAllText("$dir/probe.lua",$wrapper)
}
@{bots=@{probe="$dir/probe.lua";target="$PSScriptRoot/iron-mixed-tech-opponent.lua"};veraMap=$map;rules='full';side=0;unitCount=0;startingCredits=40000;waypoints=@(0,1);rally=@(76,100);scenarioSeed=498121141;intervalFrames=16;maxFrames=$MaxFrames;botMs=600}|ConvertTo-Json|Set-Content "$dir/config.json" -Encoding utf8NoBOM
& runtime/showcase/bin/RaArena.exe run --config "$dir/config.json" --round 1 --mode headless --lua-worker aot --out "$dir/match"
if ($LASTEXITCODE) {
    $result=Get-Content "$dir/match/results.jsonl" -Raw | ConvertFrom-Json
    if ($result.status -ne 'timeout' -or $result.reason -ne 'maxFrames reached' -or $result.faults) { exit 1 }
}
& python "$PSScriptRoot/check-iron-mixed-tech.py" "$dir/match"
exit $LASTEXITCODE
