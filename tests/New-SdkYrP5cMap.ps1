param(
    [string]$Source = 'runtime/reference-map.dat',
    [string]$Out = 'runtime/sdk-yr-p5c.dat'
)

$ErrorActionPreference = 'Stop'
$enc = [Text.Encoding]::Latin1
$map = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $Source), $enc)
$map = $map -replace '(?m)^0=95116\r?$', '0=106082' -replace '(?m)^1=106076\r?$', '1=98071'
$map = $map.Replace('[Structures]', "[Structures]`r`n1026548=Neutral,CACITY01,256,72,95,0,None,0,0,1,0,0,None,None,None,0,0")
$map += @'

[General]
BuildSpeed=0.05

[CombatDamage]
CanDetonateTimeBomb=yes
CanDetonateDeathBomb=yes
IvanTimedDelay=2400

[GAPOWR]
Power=1000
Sight=15

[GACNST]
Sight=15
SuperWeapon=IronCurtainSpecial
SuperWeapon2=ChronoSphereSpecial

[AMCV]
Sight=9

[GAWEAP]
Prerequisite=GACNST
Cost=100
Adjacent=12

[GAPILE]
Prerequisite=GACNST
Cost=100

[GADEPT]
Prerequisite=GACNST
Cost=100

[AMRADR]
Prerequisite=GACNST
Cost=100

[ORCA]
Reload=10
EmptyReload=10

[NATBNK]
Owner=Americans
Prerequisite=GACNST
TechLevel=1
Cost=100

[YAGRND]
Owner=Americans
Prerequisite=GACNST
TechLevel=1
Cost=100

[YAPOWR]
Owner=Americans
Prerequisite=GACNST
TechLevel=1
Cost=100

[GAWALL]
Prerequisite=GACNST
Cost=50

[E1]
Cost=100
Speed=10
Strength=300

[MTNK]
Cost=100
Sight=8

[TANY]
Prerequisite=GAPILE
Cost=100

[IVAN]
Owner=Americans
Prerequisite=GAPILE
Cost=100

[SCHP]
Owner=Americans
RequiredHouses=Americans
Prerequisite=GAWEAP,AMRADR
Cost=100
TechLevel=1

[SCHD]
Owner=Americans

[CAOS]
Owner=Americans
RequiredHouses=Americans
ForbiddenHouses=
Prerequisite=GAWEAP
Cost=100
TechLevel=1

[IVANBOMB]
IvanBomb=yes

[SMIN]
Owner=Americans
Prerequisite=GAWEAP
Cost=100

[ChronoSphereSpecial]
RechargeTime=0.02

[IronCurtainSpecial]
RechargeTime=0.02

[CACITY01]
Capturable=yes
CanBeOccupied=yes
MaxNumberOccupants=5

'@
$file = [IO.File]::Open($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out), [IO.FileMode]::CreateNew)
try { $file.Write($enc.GetBytes($map.ReplaceLineEndings("`r`n"))) } finally { $file.Dispose() }
