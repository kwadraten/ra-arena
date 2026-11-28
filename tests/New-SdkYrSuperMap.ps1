param(
    [string]$Source = 'runtime/reference-map.dat',
    [string]$Out = 'runtime/sdk-yr-super.dat',
    [switch]$NoTarget
)

$ErrorActionPreference = 'Stop'
$enc = [Text.Encoding]::Latin1
$map = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $Source), $enc)
$map = $map -replace '(?m)^0=95116\r?$', '0=106082' -replace '(?m)^1=106076\r?$', '1=98071'
$map += @'

[General]
BuildSpeed=0.04

[AMCV]
Sight=9

[GACNST]
Sight=21
Power=1500
SuperWeapon=IronCurtainSpecial
SuperWeapon2=ForceShieldSpecial

[E1]
Sight=2

'@
$grants = @{
    GAPOWR=@('LightningStormSpecial','PsychicRevealSpecial');
    GAPILE=@('ParaDropSpecial','AmericanParaDropSpecial');
    GADEPT=@('PsychicDominatorSpecial','GeneticConverterSpecial');
    AMRADR=@('SpyPlaneSpecial');
    NAMISL=@('NukeSpecial');
}
foreach ($type in ($grants.Keys | Sort-Object)) {
    $map += "`r`n[$type]`r`nOwner=Americans`r`nTechLevel=1`r`nPrerequisite=GACNST`r`nCost=100`r`nAdjacent=12`r`n"
    $map += "SuperWeapon=$($grants[$type][0])`r`n"
    if ($grants[$type].Count -eq 2) { $map += "SuperWeapon2=$($grants[$type][1])`r`n" }
}
foreach ($id in @('IronCurtainSpecial','ForceShieldSpecial') + ($grants.Values | ForEach-Object { $_ })) {
    $map += "`r`n[$id]`r`nRechargeTime=0.02`r`n"
    if ($NoTarget -and $id -eq 'LightningStormSpecial') { $map += "Action=None`r`n" }
}
$file = [IO.File]::Open($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out), [IO.FileMode]::CreateNew)
try { $file.Write($enc.GetBytes($map.ReplaceLineEndings("`r`n"))) } finally { $file.Dispose() }
